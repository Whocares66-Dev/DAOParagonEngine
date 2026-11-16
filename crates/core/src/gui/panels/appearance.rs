//! The character creation's appearance page: the groups and sliders the movie reads (`GUICharGen.AppearanceSliders`), the race and gender
//! index, and the morph sliders' weights (0x007FDD00, 0x007FEBB0, 0x007FE9E0, 0x00808510, 0x00805F20). Moved from the app's ui/appearance.rs (#392),
//! which reads the morph config and composes the head.

/// The groups, in the engine's order, by their talk-table names: Preset, Skin, Hair, Eyes, Nose, Mouth, Jaw / Cheeks,
/// Neck / Ears, Portrait, Voice (AppearanceSoundSetScene's PRESET_GROUP 0 and SOUNDSET_GROUP 9).
pub const GROUPS: [u32; 10] = [
    374691, 374692, 374704, 374712, 374721, 374731, 374736, 374746, 374750, 374758,
];

/// One slider as the movie reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct Slider {
    /// The engine's slider id (0x28 the head preset, 0x29 the hair, ...; DAOLib dev/CHARGEN.md's tables).
    pub id: u8,
    pub name: String,
    pub group: u8,
    /// Its value as the movie reads it.
    pub value: f32,
    /// Its value as the editor keeps it (+0x1F8 + 4 * id): a morph slider's target weight, else the value.
    pub stored: f32,
    pub min: f32,
    pub max: f32,
    pub integral: bool,
}

/// What the page reads: the groups' names and the sliders for the hero's race and gender.
#[derive(Clone, Debug, Default)]
pub struct AppearanceView {
    pub groups: Vec<String>,
    pub sliders: Vec<Slider>,
    /// The head has a beard: the Mouth and Jaw / Cheeks groups are off (seen in the game: their `.Enabled` 0 with a beard,
    /// 1 again with none).
    pub beard: bool,
}

/// A path below `GUICharGen`.
pub fn get(view: &AppearanceView, rest: &[&str]) -> Option<String> {
    match rest {
        ["AppearanceSliderGroups", n, field] => {
            let at = n.parse::<usize>().ok()?;
            let name = view.groups.get(at)?;
            match *field {
                "Name" => Some(name.clone()),
                "Enabled" => Some(u8::from(!(view.beard && BEARD_GROUPS.contains(&at))).to_string()),
                _ => None,
            }
        }
        ["AppearanceSliders", n, field] => {
            let s = view.sliders.get(n.parse::<usize>().ok()?)?;
            match *field {
                "Name" => Some(s.name.clone()),
                "Group" => Some(s.group.to_string()),
                "Value" => Some(s.value.to_string()),
                "Min" => Some(s.min.to_string()),
                "Max" => Some(s.max.to_string()),
                "Integral" => Some(u8::from(s.integral).to_string()),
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

/// The config's race and gender index (core's RaceGender) of a race (1 dwarf, 2 elf, 3 human) and a gender (1 male, 2
/// female): `GUIPaperdoll::GetRaceGenderIndex` (0x007FDCA0), for the racial type 1 dwarf 2 + female, 2 elf 4 + female, any
/// other human 0 + female, where female is any gender but 1 (`GetGender() != 1`). `GetHeroRaceGenderIndex` (0x007FDCF0) is this
/// for the paperdoll's hero (+0x58): the callers pass that creature's race and gender.
pub fn race_gender(race: i32, gender: i32) -> u8 {
    let female = u8::from(gender != 1);
    match race {
        1 => 2 + female,
        2 => 4 + female,
        _ => female,
    }
}

/// What `FISTP qword` gives for a value outside the 64-bit integers or NaN, the integer indefinite (0x0080ACE6), whose
/// low dword `LoadHeadPreset` keeps (0x0080ACEA) is 0.
const FISTP_INDEFINITE: i64 = i64::MIN;

/// `GUI::GUIPaperdoll::LoadHeadPreset` (0x0080AC50): the head preset's name the Preset slider's value (`preset`, kept at
/// +0x298 at 0x0080ACA8) picks from the hero's race and gender's `heads` (`CharGenMorphConfig`'s list at
/// `GetHeroRaceGenderIndex` + 1, 0x0080ACD4). The value is cut to a whole number, not rounded (the control word's rounding
/// bits set to truncate, 0x0080ACCB, for the `FISTP` at 0x0080ACE6), its low dword taken (0x0080ACEA) and compared with the
/// list's count unsigned (`JNC` 0x0080AD0E): a negative value or one past the end, or an empty list (0x0080ACF2), gives the
/// empty name (`ECDynArray<ECString>::s_default`, 0x0080AD21).
///
/// The rest of the load is the host's, in the exe's order: the editor reset (`ResetMorphEditor` 0x00808040), the preset loaded
/// by that name (`LoadHeadPresetByName` 0x0080AB80), the sliders read back (`ReadSlidersFromRecipe` 0x00805F20) and their
/// own targets taken out (`KeepNonSliderTargets` 0x0080AB30), then with `refresh` the head queued (`QueueMorphUpdate`
/// 0x00802BF0) when `queue` is set, else built at once (`BuildAndApplyHeadMorph(1)` 0x00809D50). Before the reset, with
/// `refresh` and not `queue`, the paper creature's model object has its slot 0xCC called (0x0080AC99), and last the
/// paperdoll's object at +0x2D0, where there is one, its slot 1 (0x0080AD6A); neither class is read.
pub fn load_head_preset(preset: f32, heads: &[String]) -> &str {
    let cut = preset.trunc();
    // The f32 range of i64: [-2^63, 2^63).
    let whole = if cut >= i64::MIN as f32 && cut < -(i64::MIN as f32) {
        cut as i64
    } else {
        FISTP_INDEFINITE
    };
    let at = whole as u32;
    heads.get(at as usize).map_or("", String::as_str)
}

/// A head preset file's first four bytes, `GFF ` (the dword compared at 0x0080ABF3).
pub const HEAD_PRESET_MAGIC: [u8; 4] = 0x2046_4647u32.to_le_bytes();
/// A head preset file's next four bytes, its version `V4.0` (the dword compared at 0x0080ABFB).
pub const HEAD_PRESET_VERSION: [u8; 4] = 0x302E_3456u32.to_le_bytes();
/// The size a head preset file must be longer than (`CMP ESI,0x1C; JBE` at 0x0080ABEE).
pub const HEAD_PRESET_HEADER_SIZE: usize = 0x1C;

/// `GUI::GUIPaperdoll::LoadHeadPresetByName` (0x0080AB80): the file found by the preset's name (`Resources::Find`
/// 0x004D5BA0; `file` none where it is not found) is loaded (`LoadHeadPresetFile(root, true)` 0x00809F50, from the file's
/// root struct) only if it has data (0x0080ABEC), is longer than its header (0x0080ABF1) and is headed `GFF V4.0`
/// (0x0080ABF9, 0x0080AC02); any other leaves the editor as it was. The file given back is the one to load.
pub fn load_head_preset_by_name(file: Option<&[u8]>) -> Option<&[u8]> {
    file.filter(|data| {
        data.len() > HEAD_PRESET_HEADER_SIZE && data[0..4] == HEAD_PRESET_MAGIC && data[4..8] == HEAD_PRESET_VERSION
    })
}

/// Each morph slider's targets, as 0x00808510 weighs them: the models its negative half moves and its positive half's (the
/// eyes' sliders move the face's, the eyes' and the lashes' meshes alike).
pub const PAIRS: [(u8, &[&str], &[&str]); 29] = [
    (0, &["UH_MTH_05a_0"], &["UH_MTH_14a_0"]),
    (1, &["UH_MTH_08a_0"], &["UH_MTH_07a_0"]),
    (2, &["UH_MTH_11a_0"], &["UH_MTH_17a_0"]),
    (3, &["UH_MTH_12a_0"], &["UH_MTH_13a_0"]),
    (
        4,
        &["UHM_EYE_03a_0", "UEM_EYE_03a_0", "ULM_EYE_03a_0"],
        &["UHM_EYE_08a_0", "UEM_EYE_08a_0", "ULM_EYE_08a_0"],
    ),
    (
        5,
        &["UHM_EYE_19a_0", "UEM_EYE_19a_0", "ULM_EYE_19a_0"],
        &["UHM_EYE_20a_0", "UEM_EYE_20a_0", "ULM_EYE_20a_0"],
    ),
    (
        6,
        &["UHM_EYE_09a_0", "UEM_EYE_09a_0", "ULM_EYE_09a_0"],
        &["UHM_EYE_06a_0", "UEM_EYE_06a_0", "ULM_EYE_06a_0"],
    ),
    (0xB, &["UH_CHK_01a_0"], &["UH_CHK_06a_0"]),
    (0xC, &["UH_CHK_02a_0"], &["UH_CHK_03a_0"]),
    (0xD, &[], &["UH_CHK_07a_0"]),
    (0xE, &["UH_CHK_13a_0"], &["UH_CHK_08a_0"]),
    (0xF, &[], &["UH_CHK_04a_0"]),
    (0x10, &["UH_BRW_02a_0"], &["UH_BRW_01a_0"]),
    (0x11, &["UH_BRW_05a_0"], &["UH_BRW_04a_0"]),
    (0x12, &["UH_JAW_02a_0"], &["UH_JAW_06a_0"]),
    (0x13, &["UH_JAW_03a_0"], &["UH_JAW_04a_0"]),
    (0x14, &["UH_JAW_05a_0"], &["UH_JAW_07a_0"]),
    (0x15, &["UH_JAW_09a_0"], &["UH_JAW_10a_0"]),
    (0x16, &["UH_NOS_07a_0"], &["UH_NOS_08a_0"]),
    (0x17, &["UH_NOS_09a_0"], &["UH_NOS_10a_0"]),
    (0x18, &["UH_NOS_11a_0"], &["UH_NOS_18a_0"]),
    (0x19, &["UH_NOS_36a_0"], &["UH_NOS_35a_0"]),
    (0x1A, &["UH_NOS_13a_0"], &["UH_NOS_15a_0"]),
    (0x1B, &["UH_NOS_33a_0"], &["UH_NOS_34a_0"]),
    (0x1C, &["UH_NOS_38a_0"], &["UH_NOS_37a_0"]),
    (0x1D, &["UH_NOS_02a_0"], &["UH_NOS_01a_0"]),
    (0x1F, &["UH_EAR_01a_0"], &["UH_EAR_06a_0"]),
    (0x20, &["UH_EAR_05a_0"], &["UH_EAR_03a_0"]),
    (0x21, &["UH_NEC_02a_0"], &["UH_NEC_03a_0"]),
];

/// The eye shapes by race and gender (0x007FE330, four each): the face's and the lashes' target of each, and its weight.
pub const EYE_SHAPES: [[(&str, &str, f32); 4]; 6] = [
    [
        ("UHM_CHM_09a_0", "ULM_CHM_09a_0", 1.0),
        ("UHM_CHM_10a_0", "ULM_CHM_10a_0", 1.0),
        ("UHM_CHM_11a_0", "ULM_CHM_11a_0", 1.0),
        ("UHM_CHM_12a_0", "ULM_CHM_12a_0", 0.8),
    ],
    [
        ("UHM_CHF_07a_0", "ULM_CHF_07a_0", 0.7),
        ("UHM_CHF_08a_0", "ULM_CHF_08a_0", 1.0),
        ("UHM_CHF_09a_0", "ULM_CHF_09a_0", 0.7),
        ("UHM_CHF_10a_0", "ULM_CHF_10a_0", 0.8),
    ],
    [
        ("UHM_CDM_02a_0", "ULM_CDM_02a_0", 0.6),
        ("UHM_CDM_03a_0", "ULM_CDM_03a_0", 0.8),
        ("UHM_CDM_04a_0", "ULM_CDM_04a_0", 0.8),
        ("UHM_CDM_05a_0", "ULM_CDM_05a_0", 0.6),
    ],
    [
        ("UHM_CDF_02a_0", "ULM_CDF_02a_0", 0.6),
        ("UHM_CDF_03a_0", "ULM_CDF_03a_0", 0.7),
        ("UHM_CDF_04a_0", "ULM_CDF_04a_0", 0.6),
        ("UHM_CDF_05a_0", "ULM_CDF_05a_0", 0.7),
    ],
    [
        ("UHM_CEM_03a_0", "ULM_CEM_03a_0", 0.7),
        ("UHM_CEM_04a_0", "ULM_CEM_04a_0", 0.7),
        ("UHM_CEM_05a_0", "ULM_CEM_05a_0", 0.8),
        ("UHM_CEM_06a_0", "ULM_CEM_06a_0", 0.7),
    ],
    [
        ("UHM_CEF_02a_0", "ULM_CEF_02a_0", 0.7),
        ("UHM_CEF_03a_0", "ULM_CEF_03a_0", 0.8),
        ("UHM_CEF_04a_0", "ULM_CEF_04a_0", 0.8),
        ("UHM_CEF_05a_0", "ULM_CEF_05a_0", 0.6),
    ],
];

/// The nose shape counts `GetNoseShapeCount` returns for the race and gender indexes 0 to 5: the values at 0x007FE621
/// (6), 0x007FE627 (4) and 0x007FE62D (5), picked by the jump table at 0x007FE638.
const NOSE_SHAPE_COUNTS: [usize; 6] = [6, 4, 6, 6, 5, 6];

/// How many nose shapes the hero's race and gender index offers: the Nose slider's top (`GUIPaperdoll::GetNoseShapeCount`
/// 0x007FE610, a jump table at 0x007FE61A over the index `GetHeroRaceGenderIndex` 0x007FDCF0 answers), and 0 for any
/// other index (0x007FE633).
pub fn get_nose_shape_count(race_gender: u8) -> usize {
    NOSE_SHAPE_COUNTS.get(usize::from(race_gender)).copied().unwrap_or(0)
}

/// The nose shapes by race and gender (0x007FE650; as many as 0x007FE610 counts: 6, 4, 6, 6, 5, 6): the face's target of
/// each and its weight. The dwarf woman's list names UH_CDF_01a_0 twice, as the exe does.
pub const NOSE_SHAPES: [&[(&str, f32)]; 6] = [
    &[
        ("UH_CHM_04a_0", 0.8),
        ("UH_CHM_02a_0", 0.8),
        ("UH_CHM_01a_0", 0.8),
        ("UH_CHM_03a_0", 0.8),
        ("UH_CHM_05a_0", 1.0),
        ("UH_CHM_06a_0", 1.0),
    ],
    &[
        ("UH_CHF_02a_0", 0.9),
        ("UH_CHF_04a_0", 0.7),
        ("UH_CHF_01a_0", 0.8),
        ("UH_CHF_03a_0", 0.7),
    ],
    &[
        ("UH_CDM_04a_0", 0.6),
        ("UH_CDM_03a_0", 0.8),
        ("UH_CDM_08a_0", 0.6),
        ("UH_CDM_09a_0", 0.7),
        ("UH_CDM_01a_0", 1.0),
        ("UH_CDM_02a_0", 0.7),
    ],
    &[
        ("UH_CDF_06a_0", 0.1),
        ("UH_CDF_03a_0", 0.6),
        ("UH_CDF_05a_0", 0.5),
        ("UH_CDF_01a_0", 0.7),
        ("UH_CDF_01a_0", 0.5),
        ("UH_CDF_04a_0", 0.6),
    ],
    &[
        ("UH_CEM_04a_0", 0.7),
        ("UH_CEM_03a_0", 0.8),
        ("UH_CEM_05a_0", 0.8),
        ("UH_CEM_02a_0", 0.8),
        ("UH_CEM_01a_0", 0.6),
    ],
    &[
        ("UH_CEF_03a_0", 0.6),
        ("UH_CEF_02a_0", 0.7),
        ("UH_CEF_06a_0", 0.7),
        ("UH_CEF_01a_0", 0.8),
        ("UH_CEF_04a_0", 0.8),
        ("UH_CEF_05a_0", 0.8),
    ],
];

/// The groups a beard turns off: Mouth and Jaw / Cheeks (`GUICharGen`'s `CharGenUpdateBeardMessage` handler, 0x00737050: with
/// the Beard slider's value above 1e-6, which `AddAppearanceSlider` 0x00739B10 keeps the place of at +0x114 (-1 with none),
/// groups 5 and 6 are made not enabled, else enabled; the beards list's first entry is empty, so a value above 0 is a
/// beard). [`AppearanceView::beard`] is that test.
pub const BEARD_GROUPS: [usize; 2] = [5, 6];

/// The sliders a beard sets to 0 (0x00809980's setters with a beard: the mouth's, the cheeks', the chin's and the jaw's).
pub const BEARD_ZEROED: [u8; 13] = [0, 1, 2, 3, 0xB, 0xC, 0xD, 0xE, 0xF, 0x12, 0x13, 0x14, 0x15];

/// The targets a beard takes out of the head (0x00809980, with the beard's part set): the jaw and chin shapes.
pub const BEARDLESS: [&str; 18] = [
    "UH_SHP_01a_0",
    "UH_SHP_02a_0",
    "UH_CHM_07a_0",
    "UH_CHM_08a_0",
    "UH_CHM_09a_0",
    "UHM_CHM_08a_0",
    "UEM_CHM_08a_0",
    "ULM_CHM_08a_0",
    "UH_CHM_10a_0",
    "UH_CHM_11a_0",
    "UHM_CEF_01a_0",
    "UEM_CEF_01a_0",
    "ULM_CEF_01a_0",
    "UH_CDM_05a_0",
    "UH_CDM_07a_0",
    "UH_CHF_05a_0",
    "UH_JAW_01a_0",
    "UH_JAW_11a_0",
];

/// One entry of the paperdoll's tattoo list (`GUIPaperdoll::TattooEntry`, 0x007FEC70): a mask texture and the component of
/// FaceM1's `mml_vTattooParameters` that carries its intensity (+0x1C).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TattooEntry {
    pub mask: String,
    pub component: i32,
}

/// The racial type of an elf, a dwarf and a human as `CCCreature::GetRacialType` answers (DAOLib dev/CHARGEN.md).
const RACIAL_DWARF: i32 = 1;
const RACIAL_ELF: i32 = 2;
const RACIAL_HUMAN: i32 = 3;

/// The paperdoll's tattoo list for a hero (`GUIPaperdoll::BuildTattooList`, 0x00804390, built as a preset loads): entry 0
/// is none (an empty mask, component 0), then the masks the hero's race and background wear, each one entry per component
/// 0 to 3 [C, in the exe's order]:
/// - a human, and an elf of any background but the Dalish (1), take `UH_PCT_H01_0T` and `UH_PCT_H02_0T`;
/// - an elf of background 1 (Dalish) or 6 takes `UH_TAT_ED1_0T` (components 2, 3, 0, 1 in that order), then `ED2`, `ED3`,
///   `ED4` (0 to 3);
/// - a dwarf of background 5 or 6 takes `UH_PCT_DN1_0T`; of background 2 or 6, `UH_PMT_001_0T` (component 3 alone) then
///   `UH_PCT_DC1_0T`;
/// - a hero of no such race and background, with no entry past the first, takes the config's `tattoos` (0x00804B48: each
///   name, components 0 to 3).
///
/// The Tattoo slider runs to this list's count less 0.999 (0x0080ADA0, 0x007FF970), so it is the elf's 17 or the human's 9,
/// not the config's count for everyone.
pub fn tattoo_list(racial_type: i32, background: i32, config_tattoos: &[String]) -> Vec<TattooEntry> {
    let entry = |mask: &str, component: i32| TattooEntry {
        mask: mask.to_owned(),
        component,
    };
    let mut list = vec![entry("", 0)];
    let four = |list: &mut Vec<TattooEntry>, mask: &str, order: [i32; 4]| {
        list.extend(order.iter().map(|c| entry(mask, *c)));
    };
    // The elf's tattoos (the 0x00804601 block).
    let elf_marks = |list: &mut Vec<TattooEntry>| {
        four(list, "UH_TAT_ED1_0T", [2, 3, 0, 1]);
        for mask in ["UH_TAT_ED2_0T", "UH_TAT_ED3_0T", "UH_TAT_ED4_0T"] {
            four(list, mask, [0, 1, 2, 3]);
        }
    };
    let human_marks = |list: &mut Vec<TattooEntry>| {
        for mask in ["UH_PCT_H01_0T", "UH_PCT_H02_0T"] {
            four(list, mask, [0, 1, 2, 3]);
        }
    };
    match racial_type {
        RACIAL_HUMAN => human_marks(&mut list),
        RACIAL_ELF if background == 1 => elf_marks(&mut list),
        RACIAL_ELF => {
            human_marks(&mut list);
            if background == 6 {
                elf_marks(&mut list);
            }
        }
        RACIAL_DWARF => {
            if background == 5 || background == 6 {
                four(&mut list, "UH_PCT_DN1_0T", [0, 1, 2, 3]);
            }
            if background == 2 || background == 6 {
                list.push(entry("UH_PMT_001_0T", 3));
                four(&mut list, "UH_PCT_DC1_0T", [0, 1, 2, 3]);
            }
        }
        _ => {}
    }
    if list.len() == 1 {
        for mask in config_tattoos {
            four(&mut list, mask, [0, 1, 2, 3]);
        }
    }
    list
}

/// Whether the hero is given the first tattoo as its preset loads (`LoadHeadPresetFile`, 0x00809F50: the race rule at its end, calling `SetTattoo(1.0)`, 0x008039B0; DAOLib
/// dev/CHARGEN.md, "The preset's load"): a Dalish elf (background 1) and a dwarf commoner (background 2) wear their people's
/// mark until the player takes it off, which is what the dwarf commoner's prompt asks about.
pub fn default_tattoo(racial_type: i32, background: i32) -> bool {
    (background == 1 && racial_type == RACIAL_ELF) || (background == 2 && racial_type == RACIAL_DWARF)
}

/// The Tattoo slider's value at and above which a tattoo is worn, for its intensity (the float at 0x00B24D80 that
/// `SetTattooIntensity` compares with +0x280 at 0x00803CB7).
pub const TATTOO_WORN_THRESHOLD: f32 = 1e-6;

/// The component of the tattoo list's default entry (`DAT_00C3955C` + 0x1C, the entry `SetTattooIntensity` takes for a place
/// past the list's end, 0x00803D2F), a static zero-filled.
pub const TATTOO_DEFAULT_COMPONENT: i32 = 0;

/// `GUI::GUIPaperdoll::SetTattooIntensity` (0x00803C80): the intensity, kept by the caller (+0x288 at 0x00803CAB), goes to
/// the component of FaceM1's [`TATTOO_PARAMETERS`] (`SetMorphMaterialFloat` 0x008029A0 at 0x00803D77) of the tattoo the
/// Tattoo slider's value (`tattoo`, +0x280) stands at, and a head update is queued (`QueueMorphUpdate` 0x00802BF0) -- only
/// where the value is not below [`TATTOO_WORN_THRESHOLD`] (`TEST AH,0x41` at 0x00803CBF: equal or unordered goes on) and
/// the list has an entry (0x00803CD0, 0x00803CE1); else none (nothing written, nothing queued).
///
/// The place is the value cut to a whole number, not rounded (the control word's rounding bits set to truncate, 0x00803CFC,
/// for the `FISTP` at 0x00803D0B), its low dword (0x00803D0F) compared with the list's count unsigned (`JNC` 0x00803D26):
/// past the end it is the default entry's [`TATTOO_DEFAULT_COMPONENT`].
pub fn set_tattoo_intensity(tattoo: f32, tattoos: &[TattooEntry]) -> Option<i32> {
    if tattoo < TATTOO_WORN_THRESHOLD || tattoos.is_empty() {
        return None;
    }
    let cut = tattoo.trunc();
    // The f32 range of i64: [-2^63, 2^63); outside it, or NaN, the integer indefinite.
    let whole = if cut >= i64::MIN as f32 && cut < -(i64::MIN as f32) {
        cut as i64
    } else {
        FISTP_INDEFINITE
    };
    let at = whole as u32;
    Some(
        tattoos
            .get(at as usize)
            .map_or(TATTOO_DEFAULT_COMPONENT, |e| e.component),
    )
}

/// The Tattoo slider's value the editor's reset leaves (+0x280, in the 200 bytes from +0x1F8 `ResetMorphEditor` 0x00808040
/// clears), which a preset's load moves the tattoo from.
pub const RESET_TATTOO: f32 = 0.0;
/// The tattoo intensity the editor's reset leaves (+0x288 made 1 by `ResetMorphEditor` 0x00808040), which a preset's load
/// gives its tattoo.
pub const RESET_TATTOO_INTENSITY: f32 = 1.0;
/// The Tattoo slider's value a preset's load gives a hero [`default_tattoo`] marks: the list's entry 1 (`SetTattoo(1.0)`,
/// the `FLD1` before the call at 0x0080AAF7).
pub const DEFAULT_TATTOO: f32 = 1.0;

/// The tattoo list's entry at a Tattoo slider's value, as `SetTattoo` (0x008039B0) and `SetTattooIntensity` pick it: the
/// value cut to a whole number (the control word's rounding bits set to truncate, 0x00803A3C, for the `FISTP` at
/// 0x00803A4B), its low dword compared with the list's count unsigned (`JNC` 0x00803A66): a negative value or one past the
/// end gives the default entry (`DAT_00C3955C`, a static zero-filled: no mask, component 0).
fn tattoo_at(value: f32, tattoos: &[TattooEntry]) -> (&str, i32) {
    let cut = value.trunc();
    // The f32 range of i64: [-2^63, 2^63); outside it, or NaN, the integer indefinite.
    let whole = if cut >= i64::MIN as f32 && cut < -(i64::MIN as f32) {
        cut as i64
    } else {
        FISTP_INDEFINITE
    };
    let at = whole as u32;
    tattoos
        .get(at as usize)
        .map_or(("", TATTOO_DEFAULT_COMPONENT), |e| (e.mask.as_str(), e.component))
}

/// `GUI::GUIPaperdoll::SetTattoo` (0x008039B0): the Tattoo slider moved from `was` (+0x280) to `value`, with the tattoo
/// intensity `intensity` (+0x288), as edits to the recipe. With an empty tattoo list (0x00803A06, 0x00803A13) the value is
/// only kept and nothing is edited. Else, in the exe's order:
/// - the old tattoo's component of FaceM1's [`TATTOO_PARAMETERS`] set to 0 (`SetMorphMaterialFloat` 0x008029A0 at
///   0x00803AB9);
/// - the value kept (0x00803AF2) and the new tattoo's mask made FaceM1's [`TATTOO_MASK`] (`SetMorphTexture` 0x00802870 at
///   0x00803B72), the empty name for none;
/// - where that mask is not empty (its length, +0x14 of the entry, at 0x00803BE5), the new tattoo's component set to the
///   intensity (0x00803C34).
///
/// Each tattoo is the list's entry at its value as [`tattoo_at`] picks it. The caller keeps the value and then queues a head
/// update (`QueueMorphUpdate` 0x00802BF0 at 0x00803C60) where the list has an entry; the token the paperdoll's +0x154 holds,
/// `value != 0` (its slot 0x54, 0x008039FC), is `Paperdoll.HasTattoo`, read from the slider (interface tree).
pub fn set_tattoo(was: f32, value: f32, intensity: f32, tattoos: &[TattooEntry]) -> Vec<Edit> {
    if tattoos.is_empty() {
        return Vec::new();
    }
    let (_, old) = tattoo_at(was, tattoos);
    let (mask, component) = tattoo_at(value, tattoos);
    let mut edits = vec![
        Edit::Value(FACE_NODE, TATTOO_PARAMETERS, old, 0.0),
        Edit::Texture(FACE_NODE, TATTOO_MASK, mask.to_owned()),
    ];
    if !mask.is_empty() {
        edits.push(Edit::Value(FACE_NODE, TATTOO_PARAMETERS, component, intensity));
    }
    edits
}

/// The tint slots the tattoo colour fills (`GUIPaperdoll::SetTattooColor`, 0x00804F60: its entry of `tattoo_colors` into four
/// slots, +0xA8, +0xC4, +0xE0 and +0xFC of the recipe's tints, 0x1C each): 6 to 9. (DAOLib dev/CHARGEN.md says three, 6 to 8;
/// the code writes four.)
pub const TATTOO_TINT_SLOTS: [u32; 4] = [6, 7, 8, 9];

/// `GUI::GUIPaperdoll::SetTattooColor` (0x00804F60): the tint the TattooColor slider's value (`value`, kept by the caller at
/// +0x284, 0x00804F7F) picks from `tattoo_colors` (`CharGenMorphConfig`'s list at +0x210), which goes into each of
/// [`TATTOO_TINT_SLOTS`] (`wstring::operator=` 0x004C2AB0 at 0x0080501C, 0x008050A8, 0x00805134, 0x008051C0) before a head
/// update is queued (`QueueMorphUpdate` 0x00802BF0 at 0x008051C7).
///
/// The place is the value cut to a whole number, not rounded (the control word's rounding bits set to truncate, 0x00804F72,
/// for the `FISTP` at 0x00804F89), its low dword (0x00804F8D) compared with the list's count unsigned (`JNC` 0x00804FC6): a
/// negative value or one past the end, or an empty list (0x00804FAA), gives the empty name (`ECDynArray<ECString>::s_default`,
/// 0x00804FD9).
pub fn set_tattoo_color(value: f32, colors: &[String]) -> &str {
    let cut = value.trunc();
    // The f32 range of i64: [-2^63, 2^63); outside it, or NaN, the integer indefinite.
    let whole = if cut >= i64::MIN as f32 && cut < -(i64::MIN as f32) {
        cut as i64
    } else {
        FISTP_INDEFINITE
    };
    let at = whole as u32;
    colors.get(at as usize).map_or("", String::as_str)
}

/// One thing the editor's reset and a preset's load put in the recipe that the preset file may not say: a tint by its slot,
/// a component of a node's material vector parameter (`index / 4` the vector), or a node's texture. The host applies it to
/// its parsed preset.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// A part's model by its slot (0 face, 1 eyes, 2 hair, 3 beard, 4 neck, 5 lashes; "" for none).
    Part(u32, String),
    Tint(u32, String),
    Value(&'static str, &'static str, i32, f32),
    Texture(&'static str, &'static str, String),
}

/// The head's material node the editor's material values go to.
pub const FACE_NODE: &str = "FaceM1";
/// FaceM1's facial hair colour, a vector parameter.
pub const FACIAL_HAIR_COLOUR: &str = "g_vFacialHairColour";
/// FaceM1's facial hair weights: components 0 to 3 the eyebrows, 4 to 7 the stubble.
pub const FACIAL_HAIR_WEIGHTS: &str = "g_vFacialHairWeights";
/// The facial hair colour the reset gives (`ResetMorphEditor` 0x00808040: the floats at 0x00B26070, 0x00B26074 and
/// 0x00AF88AC, then 1, made a vector at 0x00808445).
pub const RESET_FACIAL_HAIR_COLOUR: [f32; 4] = [0.08, 0.04, 0.05, 1.0];
/// The vectors of [`TATTOO_PARAMETERS`] the reset sets to (1, 1, 1, 1): 1 to 4 (0x00808243, 0x008082C4, 0x00808346,
/// 0x008083C7).
pub const RESET_TATTOO_VECTORS: std::ops::RangeInclusive<usize> = 1..=4;
/// The component of [`FACIAL_HAIR_WEIGHTS`] the reset sets to 0 (`PUSH 0x4` at 0x008084B0): the stubble's first.
pub const RESET_FACIAL_HAIR_COMPONENT: i32 = 4;

/// `GUI::GUIPaperdoll::ResetMorphEditor` (0x00808040): what the editor's reset leaves in a new recipe (`HeadPreset`, made at
/// 0x008080A7 in place of the old, 6 parts and 12 tints), as edits made only where the preset file loaded after it (`file`,
/// what it alone composes; none for no preset) has no value, the file's own standing. The host parses the file first and
/// makes these edits on it, where the exe resets first and loads over the reset (`LoadHeadPresetFile` 0x00809F50: a tint
/// only where the file's is not empty, its material values and vectors pushed after the reset's without a look for one
/// already there), so a material value counts as the file's where the file's parameter reaches its vector:
/// - the tattoo colour, `SetTattooColor(0)` (0x0080812D, core's [`set_tattoo_color`] over `tattoo_colors`) into each of
///   [`TATTOO_TINT_SLOTS`];
/// - FaceM1's [`TATTOO_PARAMETERS`] vectors [`RESET_TATTOO_VECTORS`] (1, 1, 1, 1) and [`FACIAL_HAIR_COLOUR`]'s vector 0
///   [`RESET_FACIAL_HAIR_COLOUR`] (`SetMorphMaterialVector` 0x00802AB0);
/// - [`FACIAL_HAIR_WEIGHTS`]' component [`RESET_FACIAL_HAIR_COMPONENT`] 0 (`SetMorphMaterialFloat` 0x008029A0 at
///   0x008084C9).
///
/// The three base targets set to 0 with add (`SetMorphTargetWeight` 0x00807D10 at 0x0080815C, 0x00808198, 0x008081D4) are
/// pushed at 0 and erased again, the weight within 0.001 of 0 (0x00807EB3 to 0x00807EEC): the recipe holds none of them.
/// The sliders' store (+0x1F8, 200 bytes cleared, the intensities +0x21C, +0x2B4, +0x2BC and +0x288 made 1, the eyebrows
/// +0x28C and their colour +0x294 made -1) is read back from the recipe after the load (`ReadSlidersFromRecipe` 0x00805F20,
/// core's [`sliders`]); the building byte (+0xD8) set around the colour keeps it from queueing a head, which the host makes
/// once the load is done.
///
/// Left: a file that itself names the stubble's component [`RESET_FACIAL_HAIR_COMPONENT`] has in the exe two entries of
/// it, the reset's 0 first, and the read-back finds the first (`FindMorphMaterialParam` 0x007FF760, the stubble's bits at
/// 0x0080731B): the Stubble slider's bit 0 reads clear whatever the file says. Here the file's value is read. That is the
/// read-back's rule (0x00805F20, [`sliders`]) over a recipe holding both entries, which the host's parsed preset, one
/// value to an index, cannot hold.
pub fn reset_morph_editor(file: Option<&PresetHead>, tattoo_colors: &[String]) -> Vec<Edit> {
    let mut edits = Vec::new();
    let colour = set_tattoo_color(0.0, tattoo_colors);
    for slot in TATTOO_TINT_SLOTS {
        let has = file
            .and_then(|m| m.tints.get(slot as usize))
            .is_some_and(|t| !t.is_empty());
        if !has {
            edits.push(Edit::Tint(slot, colour.to_owned()));
        }
    }
    let vectors = |parameter: &str| {
        file.and_then(|m| m.face_vectors.iter().find(|(n, _)| n.eq_ignore_ascii_case(parameter)))
            .map_or(0, |(_, v)| v.len())
    };
    for k in RESET_TATTOO_VECTORS {
        if vectors(TATTOO_PARAMETERS) <= k {
            for c in 0..4 {
                edits.push(Edit::Value(FACE_NODE, TATTOO_PARAMETERS, (4 * k + c) as i32, 1.0));
            }
        }
    }
    if vectors(FACIAL_HAIR_COLOUR) == 0 {
        for (c, v) in RESET_FACIAL_HAIR_COLOUR.into_iter().enumerate() {
            edits.push(Edit::Value(FACE_NODE, FACIAL_HAIR_COLOUR, c as i32, v));
        }
    }
    if vectors(FACIAL_HAIR_WEIGHTS) <= (RESET_FACIAL_HAIR_COMPONENT / 4) as usize {
        edits.push(Edit::Value(
            FACE_NODE,
            FACIAL_HAIR_WEIGHTS,
            RESET_FACIAL_HAIR_COMPONENT,
            0.0,
        ));
    }
    edits
}

/// A morph slider's two scales for a race and gender (0x007FDD00): the weight of its negative half's end and of its
/// positive half's, 1 and 1 where the exe has none. The elf man's (4) falls through to the elf woman's for an id it does not
/// list, as the exe's switch does.
pub fn scales(rg: u8, id: u8) -> (f32, f32) {
    let man = |id: u8| match id {
        0 | 0x12 | 0x1C => Some((0.8, 0.8)),
        2 | 4 | 0x14 | 0x17 | 0x1A => Some((0.8, 1.0)),
        6 => Some((0.5, 0.3)),
        0xB | 0x1B => Some((0.4, 1.0)),
        0xC => Some((0.5, 0.4)),
        0xE => Some((1.0, 0.5)),
        0xF | 0x21 => Some((1.0, 0.4)),
        0x11 | 0x19 => Some((1.0, 0.8)),
        0x13 | 0x16 | 0x1F => Some((1.0, 0.6)),
        0x15 => Some((0.6, 0.4)),
        0x18 => Some((0.5, 0.6)),
        0x1D => Some((0.6, 0.6)),
        0x20 => Some((0.2, 1.0)),
        _ => None,
    };
    let woman = |id: u8| match id {
        0 | 2 | 0x13 | 0x15 | 0x16 | 0x19 => Some((0.6, 0.6)),
        4 | 0x1F => Some((0.6, 1.0)),
        6 => Some((0.5, 0.3)),
        0xC => Some((0.5, 0.4)),
        0xD => Some((1.0, 0.7)),
        0xE => Some((1.0, 0.5)),
        0x10 => Some((0.8, 0.8)),
        0x11 | 0x12 => Some((0.8, 0.6)),
        0x14 | 0x1C => Some((0.6, 0.8)),
        0x17 | 0x1A => Some((0.2, 0.8)),
        0x18 => Some((0.5, 0.6)),
        0x1B => Some((0.3, 0.8)),
        0x1D => Some((0.3, 1.0)),
        0x20 => Some((0.2, 1.0)),
        0x21 => Some((0.6, 0.4)),
        _ => None,
    };
    let dwarf = |id: u8| match id {
        0 => Some((0.8, 0.6)),
        6 => Some((0.3, 0.3)),
        0xC | 0x21 => Some((1.0, 0.4)),
        0xE => Some((0.1, 0.5)),
        0x15 => Some((1.0, 0.5)),
        0x18 => Some((0.6, 0.8)),
        _ => None,
    };
    let dwarf_woman = |id: u8| match id {
        0 | 0x15 => Some((0.8, 0.6)),
        2 => Some((0.8, 1.0)),
        6 => Some((0.6, 0.3)),
        0xC | 0xE => Some((1.0, 0.5)),
        0x11 => Some((1.0, 0.6)),
        0x12 => Some((0.6, 0.8)),
        0x16 | 0x19 | 0x1C | 0x21 => Some((0.6, 1.0)),
        0x17 => Some((0.3, 0.6)),
        0x18 => Some((0.5, 0.6)),
        0x1A | 0x1B | 0x1D => Some((0.3, 1.0)),
        _ => None,
    };
    let elf = |id: u8| match id {
        0 | 4 | 0x12 => Some((0.8, 0.8)),
        2 => Some((0.7, 0.6)),
        6 => Some((0.5, 0.3)),
        0xB | 0x20 => Some((0.4, 1.0)),
        0xC => Some((0.5, 0.4)),
        0xE => Some((1.0, 0.5)),
        0x10 => Some((1.0, 0.8)),
        0x11 | 0x13 | 0x1F => Some((1.0, 0.6)),
        0x14 | 0x16 => Some((0.6, 1.0)),
        0x15 => Some((0.6, 0.8)),
        0x18 => Some((0.5, 0.6)),
        0x19 | 0x1C => Some((0.6, 0.6)),
        0x1A | 0x1B => Some((0.5, 0.8)),
        0x1D => Some((0.4, 0.6)),
        0x21 => Some((0.8, 0.2)),
        _ => None,
    };
    let elf_woman = |id: u8| match id {
        0 | 4 | 0x12 | 0x15 => Some((0.6, 0.6)),
        2 => Some((0.5, 1.0)),
        6 => Some((0.5, 0.3)),
        0xB | 0x20 => Some((0.4, 1.0)),
        0xC | 0x18 => Some((0.5, 0.4)),
        0xE => Some((1.0, 0.5)),
        0x10 => Some((0.6, 1.0)),
        0x11 => Some((1.0, 0.6)),
        0x13 => Some((0.8, 0.5)),
        0x14 => Some((0.6, 0.8)),
        0x16 => Some((0.6, 0.3)),
        0x17 => Some((0.2, 0.5)),
        0x19 => Some((0.6, 0.4)),
        0x1A => Some((0.2, 1.0)),
        0x1B => Some((0.3, 0.6)),
        0x1C => Some((0.4, 0.8)),
        0x1D => Some((0.3, 0.5)),
        0x21 => Some((0.4, 0.3)),
        _ => None,
    };
    match rg {
        0 => man(id),
        1 => woman(id),
        2 => dwarf(id),
        3 => dwarf_woman(id),
        4 => elf(id).or_else(|| elf_woman(id)),
        5 => elf_woman(id),
        _ => None,
    }
    .unwrap_or((1.0, 1.0))
}

/// Whether a morph slider runs inverted (Cheek Shallow / Full, 0xD) and whether it is signed (all but Ear Size, 0x20): the
/// flags each setter gives 0x007FEBB0 and each getter 0x007FE9E0.
pub fn flags(id: u8) -> (bool, bool) {
    (id == 0xD, id != 0x20)
}

/// Whether a slider is one of the morph weights (0 to 0x21 but the eye colour, the eye shadow, the eye shape and the nose
/// shape).
pub fn is_weight(id: u8) -> bool {
    id <= 0x21 && !matches!(id, 7 | 8 | 9 | 0xA | 0x1E)
}

/// A morph slider's value as the movie gives it made the weight the editor keeps (0x007FEBB0).
pub fn weight(rg: u8, id: u8, v: f32) -> f32 {
    let (lo, hi) = scales(rg, id);
    let (invert, signed) = flags(id);
    if signed {
        let s = if v < 0.0 { lo } else { hi };
        if invert { s - s * v } else { s * v }
    } else if invert {
        hi - (lo + hi) * (v + 1.0) * 0.5
    } else {
        (v + 1.0) * 0.5 * (lo + hi) - lo
    }
}

/// A morph slider's kept weight as the movie is shown it (0x007FE9E0), -1 to 1.
pub fn shown(rg: u8, id: u8, w: f32) -> f32 {
    if !is_weight(id) {
        return w;
    }
    let (lo, hi) = scales(rg, id);
    let (invert, signed) = flags(id);
    if !signed {
        if lo + hi < 0.001 {
            return if invert { 1.0 } else { 0.0 };
        }
        let f = 2.0 * (w + lo) / (lo + hi);
        return (if invert { 1.0 - f } else { f - 1.0 }).clamp(-1.0, 1.0);
    }
    if w < -0.001 {
        let w = if invert { lo - w } else { w };
        (w / lo).max(-1.0)
    } else if w <= 0.001 {
        if invert { 1.0 } else { 0.0 }
    } else {
        let w = if invert { hi - w } else { w };
        (w / hi).min(1.0)
    }
}

/// The morph sliders' and the eye and nose shapes' values as 0x00805F20 reads them back from a preset's targets: a pair's
/// positive target's weight less its negative one's (the face's target for the eyes' sliders), a shape the first of the race
/// and gender's whose target weighs more than 0.001, counted from 1 (0 for none).
pub fn read_back(rg: u8, models: &[(String, f32)]) -> Vec<(u8, f32)> {
    let weight_of = |name: &str| {
        models
            .iter()
            .find(|(m, _)| m.eq_ignore_ascii_case(name))
            .map_or(0.0, |(_, w)| *w)
    };
    let mut out: Vec<(u8, f32)> = PAIRS
        .iter()
        .map(|(id, negative, positive)| {
            let side = |names: &[&str]| names.first().map_or(0.0, |n| weight_of(n));
            (*id, side(positive) - side(negative))
        })
        .collect();
    let rg = usize::from(rg.min(5));
    let eye = EYE_SHAPES[rg]
        .iter()
        .position(|(face, _, _)| weight_of(face) > 0.001)
        .map_or(0.0, |i| (i + 1) as f32);
    let nose = NOSE_SHAPES[rg]
        .iter()
        .position(|(face, _)| weight_of(face) > 0.001)
        .map_or(0.0, |i| (i + 1) as f32);
    out.push((0xA, eye));
    out.push((0x1E, nose));
    out
}

/// The morph config's lists for the hero's race and gender, by kind (`heads`, `hairs`, `beards`, `skins`, ...): the host
/// binds its config (daolib-sys's `MorphConfig::list`) to the race and gender; a kind the config has no list of is empty.
pub type Lists<'a> = dyn Fn(&str) -> &'a [String] + 'a;

/// What a head preset's composed morph gives the sliders' first values: its parts and tints by slot, its FaceM1 node's
/// textures and vectors, and its HairM1 node's vectors (each empty where the preset has no such node).
#[derive(Clone, Copy, Debug, Default)]
pub struct PresetHead<'a> {
    pub parts: &'a [String],
    pub tints: &'a [String],
    pub face_textures: &'a [(String, String)],
    pub face_vectors: &'a [(String, Vec<[f32; 4]>)],
    pub hair_vectors: &'a [(String, Vec<[f32; 4]>)],
}

/// `GetPortraitExpressionMax` (0x007FDC90) returns this constant.
pub const EXPRESSION_MAX: f32 = 0.133_333_34;
pub const TATTOO_MASK: &str = "mml_tTattooMask";
pub const TATTOO_PARAMETERS: &str = "mml_vTattooParameters";

/// The head preset a race and gender is offered at a value of the Preset slider (the config's `heads`, the first
/// `HM_CPS_P01.mop`; core's [`load_head_preset`], 0x0080AC50, takes the entry at the slider's value cut to a whole number,
/// none past the list's end or below 0). The slider's setter is `SetHeadPreset` (0x0080AD80:
/// `LoadHeadPreset(value, true, true)`), its getter `GetHeadPreset` (0x007FDBF0: the value at +0x298); the file is taken as
/// `LoadHeadPresetByName` (0x0080AB80) does: found by name, and used only if it is a `GFF V4.0` file of more than 0x1C
/// bytes (core's [`load_head_preset_by_name`]; any other leaves no preset).
pub fn preset(lists: &Lists, at: f32) -> Option<String> {
    let name = load_head_preset(at, lists("heads"));
    (!name.is_empty()).then(|| name.to_owned())
}

/// The sliders the engine builds for a race and gender (0x0080ADA0), their first values read back from the head preset
/// (`preset` composed, `models` its targets; 0x00805F20) at value `at` of the Preset slider (+0x298, which its getter
/// `GetHeadPreset` 0x007FDBF0 returns as kept).
pub fn sliders(
    lists: &Lists,
    race: i32,
    gender: i32,
    background: i32,
    preset: Option<&PresetHead>,
    models: &[(String, f32)],
    at: f32,
    name: &dyn Fn(u32) -> String,
) -> Vec<Slider> {
    let rg = race_gender(race, gender);
    // `GetGender() == 1` (0x007FDCA0's test).
    let male = gender == 1;
    // A beard where the race and gender's beards list is not empty (0x0080ADA0: the list's count tested for 0, then the
    // slider's top its count less one); the stubble for a male not an elf (racial type 2, 0x0080ADA0's `GetRacialType() == 2`).
    let beards = male && !lists("beards").is_empty();
    let stubble = male && race != 2;
    // A list slider's top: its list's last entry.
    let top = |kind: &str| lists(kind).len().saturating_sub(1) as f32;
    let mut out = Vec::new();
    let mut add = |id: u8, label: u32, group: u8, min: f32, max: f32, integral: bool| {
        out.push(Slider {
            id,
            name: if label == 0 { String::new() } else { name(label) },
            group,
            value: 0.0,
            stored: 0.0,
            min,
            max,
            integral,
        });
    };
    // Preset: the head preset (0x28), unlabelled.
    add(0x28, 0, 0, 0.0, top("heads"), true);
    // Skin.
    add(0x2C, 374693, 1, 0.0, top("skins"), true);
    add(0x2D, 374694, 1, 0.0, top("skin_colors"), true);
    if !male {
        add(0x2E, 374695, 1, 0.0, top("blush_makeup_colors"), true);
        add(0x2F, 374696, 1, 0.0, 1.0, false);
        add(0x30, 374697, 1, 0.0, top("lip_makeup_colors"), true);
        add(0x31, 374698, 1, 0.0, 1.0, false);
        add(8, 374699, 1, 0.0, top("eyes_makeup_colors"), true);
        add(9, 374700, 1, 0.0, 1.0, false);
    }
    // The tattoo's top is the paperdoll's tattoo list's count less 0.999 (0x0080BC0F to 0x0080BC26: 0x007FF970's count of
    // +0x2C4, the double at 0x00AF0EB0); that list is the hero's own, by race and background (BuildTattooList 0x00804390,
    // core's `tattoo_list`: the game's 8.001 for a human's nine, 16.001 for a Dalish elf's seventeen).
    let tattoo_list = tattoo_list(race, background, lists("tattoos"));
    add(0x22, 374701, 1, 0.0, tattoo_list.len() as f32 - 0.999, true);
    add(0x23, 374702, 1, 0.0, top("tattoo_colors"), true);
    add(0x24, 374703, 1, 0.4, 1.0, false);
    // Hair.
    add(0x29, 374704, 2, 0.0, top("hairs"), true);
    if beards {
        add(0x2A, 374705, 2, 0.0, top("beards"), true);
    }
    add(
        0x2B,
        if beards { 374706 } else { 374707 },
        2,
        0.0,
        top("hair_colors"),
        true,
    );
    add(0x25, 374708, 2, -1.0, 3.0, true);
    if stubble {
        add(0x26, 374709, 2, 0.0, 15.0, true);
    }
    add(
        0x27,
        if stubble { 374710 } else { 374711 },
        2,
        0.0,
        top("brow_stubble_colors"),
        true,
    );
    // Eyes.
    add(0xA, 374713, 3, 0.0, 4.0, true);
    add(6, 374714, 3, -1.0, 1.0, false);
    add(4, 374716, 3, -1.0, 1.0, false);
    add(5, 374717, 3, -1.0, 1.0, false);
    add(7, 374718, 3, 0.0, top("eyes_colors"), true);
    add(0x10, 374719, 3, -1.0, 1.0, false);
    add(0x11, 374720, 3, -1.0, 1.0, false);
    // Nose: 0 to the race and gender's shapes' count (`GetNoseShapeCount` 0x007FE610, called by `BuildSliderEntries` at
    // 0x0080B6BF).
    add(0x1E, 374722, 4, 0.0, get_nose_shape_count(rg) as f32, true);
    for (id, label) in [
        (0x1B, 374723),
        (0x19, 374724),
        (0x18, 374725),
        (0x1D, 374726),
        (0x16, 374727),
        (0x17, 374728),
        (0x1A, 374729),
        (0x1C, 374730),
    ] {
        add(id, label, 4, -1.0, 1.0, false);
    }
    // Mouth.
    for (id, label) in [(0, 374732), (1, 374733), (2, 374734), (3, 374735)] {
        add(id, label, 5, -1.0, 1.0, false);
    }
    // Jaw / Cheeks: Cheek Width and Cheek Shallow / Full run 0 to 1.
    for (id, label, min) in [
        (0xB, 374737, -1.0),
        (0xF, 374738, 0.0),
        (0xC, 374739, -1.0),
        (0xD, 374740, 0.0),
        (0xE, 374741, -1.0),
        (0x12, 374742, -1.0),
        (0x13, 374743, -1.0),
        (0x14, 374744, -1.0),
        (0x15, 374745, -1.0),
    ] {
        add(id, label, 6, min, 1.0, false);
    }
    // Neck / Ears.
    for (id, label) in [(0x1F, 374747), (0x20, 374748), (0x21, 374749)] {
        add(id, label, 7, -1.0, 1.0, false);
    }
    // Portrait: the portrait's camera and backdrop (0x32 to 0x36, 0x38 the backdrop; 0x0080C043 to 0x0080C3E8; 0x37 is added
    // at 0x0073A43C but not built). The expression's top is what GetPortraitExpressionMax (0x007FDC90) returns, a constant 0.13333334
    // (BuildSliderEntries calls it at 0x0080C372).
    add(0x32, 374751, 8, -30.0, 30.0, false);
    add(0x33, 374752, 8, -45.0, 45.0, false);
    add(0x34, 374753, 8, 0.5, 0.72, false);
    add(0x35, 374754, 8, -0.036, 0.036, false);
    add(0x36, 374755, 8, -0.02, 0.1, false);
    add(0x38, 374756, 8, 1.0, 20.0, true);
    add(0x39, 374757, 8, 0.0, 0.133_333, false);
    // `GetPortraitExpressionMax` (0x007FDC90) returns the constant [`EXPRESSION_MAX`], which the slider's top is.
    out.last_mut().expect("added above").max = EXPRESSION_MAX;
    let read = read_back(rg, models);
    let beard = preset.and_then(|m| m.parts.get(3)).is_some_and(|b| !b.is_empty());
    for s in &mut out {
        if beard && BEARD_ZEROED.contains(&s.id) {
            s.stored = weight(rg, s.id, 0.0);
            s.value = 0.0;
        } else if s.id == 0x28 {
            s.stored = at;
            s.value = s.stored;
        } else if let Some(stored) = read.iter().find(|(id, _)| *id == s.id).map(|(_, w)| *w) {
            s.stored = stored;
            s.value = shown(rg, s.id, stored);
        } else {
            s.stored = first_value(lists, s.id, preset, &tattoo_list);
            s.value = s.stored;
        }
    }
    out
}

/// The value above which `ReadSlidersFromRecipe` (0x00805F20) takes a material component as set: the float 1e-6 at
/// 0x00B24D80, compared for the tattoo's component (0x00806FA4), the eyebrows (0x00807288) and the stubble (0x0080736B).
pub const RECIPE_COMPONENT_SET: f32 = 1e-6;

/// The value the eyebrows read back as where none of their components is set (the float -1.0 at 0x00AE2E00 stored at
/// 0x008071EA): no eyebrows.
pub const NO_EYEBROWS: f32 = -1.0;

/// The make-up's and the tattoo's intensity where the recipe has no such component (`FLD1` stored at 0x00806335,
/// 0x00807144, 0x008078CB and 0x008079DA before the component is looked for).
pub const RECIPE_INTENSITY_DEFAULT: f32 = 1.0;

/// A list slider's first value, as `GUI::GUIPaperdoll::ReadSlidersFromRecipe` (0x00805F20) reads it back from the head
/// preset's recipe; with no preset, as the editor's reset leaves it. The portrait sliders' (0x32 to 0x39) are the paper
/// creature's portrait record's, given by the caller (`portrait::paper_default`).
///
/// - A colour is its tint's place in its config list (`GetListIndex` 0x007FFB70: 0 where it is not listed): the skin's
///   tint 0 in `skin_colors` (0x008077F0), the lips' 1 in `lip_makeup_colors` (0x0080796E), the eyes' 2 in `eyes_colors`
///   (0x008062B4), the hair's 3 in `hair_colors` (0x008076B3), the eye shadow's 4 in `eyes_makeup_colors` (0x008062F3),
///   the blush's 5 in `skin_colors` too (the list at config +0x1A0 again, 0x0080785C), the tattoo's 6 in `tattoo_colors`
///   (0x008070D5) and the eyebrows' 10 in `brow_stubble_colors` (0x008073BE).
/// - The skin is FaceM1's `mml_tDiffuse` texture's place in `skins` (0x00807787), 0 with no such texture; the beard part 3's
///   place in the hero's `beards` (0x00807647).
/// - The hair is the first of the hero's `hairs` whose name is part 2 and whose cut is the one HairM1's
///   `g_vFacialHairWeights` says: 1 more than the first of its components 4 to 7 above 0 (0x008074C7), 0 for none
///   (0x00807500 to 0x00807633); 0 where none is both.
/// - The make-up's intensities are FaceM1's `mml_vTintMaskColours` components 0 lips (0x00807A18), 1 eye shadow
///   (0x0080636F) and 2 blush (0x00807909), each [`RECIPE_INTENSITY_DEFAULT`] where the recipe has none.
/// - The eyebrows are the first of FaceM1's `g_vFacialHairWeights` components 0 to 3 above [`RECIPE_COMPONENT_SET`],
///   [`NO_EYEBROWS`] for none (0x008071F4 to 0x008072C0); the stubble its components 4 to 7 above it as bits 0 to 3
///   (0x008072D0 to 0x008073B0).
/// - The tattoo, where FaceM1 has an `mml_tTattooMask` texture (0x00806ED3): the component is the first of
///   `mml_vTattooParameters`' 0 to 3 above [`RECIPE_COMPONENT_SET`], 0 for none (0x00806E9B); the value the last entry of
///   the hero's tattoo list with that mask and component (the walk at 0x00806FE0 goes on past a match), 0 for none. Its
///   intensity is that component of `mml_vTattooParameters` (0x00807185), [`RECIPE_INTENSITY_DEFAULT`] where there is none.
///
/// Names are matched without case or extension, as the composed preset gives them.
fn first_value(lists: &Lists, id: u8, preset: Option<&PresetHead>, tattoos: &[TattooEntry]) -> f32 {
    let bare = |n: &str| n.rsplit_once('.').map_or(n, |(b, _)| b).to_ascii_lowercase();
    // An entry's place in a list.
    let place = |kind: &str, name: &str| -> f32 {
        let name = bare(name);
        lists(kind)
            .iter()
            .position(|e| bare(e) == name)
            .map_or(0.0, |p| p as f32)
    };
    let tint = |slot: usize| preset.and_then(|m| m.tints.get(slot)).map_or("", String::as_str);
    let part = |slot: usize| preset.and_then(|m| m.parts.get(slot)).map_or("", String::as_str);
    let textures = preset.map_or(&[][..], |m| m.face_textures);
    let texture = |parameter: &str| {
        textures
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(parameter))
            .map(|(_, t)| t.as_str())
    };
    // A component of one of a node's vector parameters, the vectors laid end to end (`FindMorphMaterialParam` 0x007FF760:
    // none where the recipe has no such component).
    let component_of = |vectors: &[(String, Vec<[f32; 4]>)], parameter: &str, at: usize| -> Option<f32> {
        vectors
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(parameter))
            .and_then(|(_, v)| v.get(at / 4).map(|v| v[at % 4]))
    };
    let face = |parameter: &str, at: usize| component_of(preset.map_or(&[][..], |m| m.face_vectors), parameter, at);
    let hair = |parameter: &str, at: usize| component_of(preset.map_or(&[][..], |m| m.hair_vectors), parameter, at);
    let set = |v: Option<f32>| v.is_some_and(|v| v > RECIPE_COMPONENT_SET);
    // The tattoo's component: with a mask texture, the first of 0 to 3 set; else, or with none set, 0.
    let tattoo_component = || {
        texture(TATTOO_MASK)
            .and_then(|_| (0..4).find(|c| set(face(TATTOO_PARAMETERS, *c))))
            .unwrap_or(0)
    };
    match id {
        0x2C => texture("mml_tDiffuse").map_or(0.0, |t| place("skins", t)),
        0x2D => place("skin_colors", tint(0)),
        0x30 => place("lip_makeup_colors", tint(1)),
        7 => place("eyes_colors", tint(2)),
        0x2B => place("hair_colors", tint(3)),
        8 => place("eyes_makeup_colors", tint(4)),
        0x2E => place("skin_colors", tint(5)),
        0x27 => place("brow_stubble_colors", tint(10)),
        0x29 => {
            let cut = (0..4)
                .find(|c| hair("g_vFacialHairWeights", 4 + c).is_some_and(|v| v > 0.0))
                .map_or(0, |c| c + 1);
            let name = bare(part(2));
            let cuts = lists("hair_cuts");
            let cut_of = |i: usize| cuts.get(i).and_then(|c| c.parse::<usize>().ok()).unwrap_or(0);
            (0..lists("hairs").len())
                .find(|&i| bare(&lists("hairs")[i]) == name && cut_of(i) == cut)
                .map_or(0.0, |p| p as f32)
        }
        0x2A => place("beards", part(3)),
        0x31 => face("mml_vTintMaskColours", 0).unwrap_or(RECIPE_INTENSITY_DEFAULT),
        9 => face("mml_vTintMaskColours", 1).unwrap_or(RECIPE_INTENSITY_DEFAULT),
        0x2F => face("mml_vTintMaskColours", 2).unwrap_or(RECIPE_INTENSITY_DEFAULT),
        0x25 => (0..4)
            .find(|c| set(face("g_vFacialHairWeights", *c)))
            .map_or(NO_EYEBROWS, |c| c as f32),
        0x26 => (0..4)
            .filter(|b| set(face("g_vFacialHairWeights", 4 + b)))
            .fold(0u32, |bits, b| bits | 1 << b) as f32,
        0x23 => place("tattoo_colors", tint(6)),
        0x22 => texture(TATTOO_MASK).map_or(0.0, |mask| {
            let mask = bare(mask);
            let c = tattoo_component() as i32;
            tattoos
                .iter()
                .rposition(|e| bare(&e.mask) == mask && e.component == c)
                .map_or(0.0, |p| p as f32)
        }),
        0x24 => face(TATTOO_PARAMETERS, tattoo_component()).unwrap_or(RECIPE_INTENSITY_DEFAULT),
        _ => 0.0,
    }
}

/// The sliders the movie has moved, with their values: those whose written value (`GUICharGen.AppearanceSliders.<n>.Value`)
/// differs from the one they were built with.
pub fn moved(sliders: &[Slider], written: &std::collections::HashMap<String, String>) -> Vec<(u8, f32)> {
    sliders
        .iter()
        .enumerate()
        .filter_map(|(at, s)| {
            let v = written
                .get(&format!("GUICharGen.AppearanceSliders.{at}.Value"))?
                .parse::<f32>()
                .ok()?;
            ((v - s.value).abs() > 1e-4).then_some((s.id, v))
        })
        .collect()
}

/// `GUI::GUIPaperdoll::CommandCreateMorph::Execute` (0x007C11D0): what the head's build leaves of the editor, and the moved
/// sliders the head then stands made from. The command builds the recipe (`BuildMorphRecipe` 0x00809980 at 0x007C130E) with
/// the paperdoll's building byte (+0xD8) set before it (0x007C12F5) and cleared after it (0x007C1316), and
/// `QueueMorphUpdate` (0x00802BF0) queues nothing while that byte is set (0x00802BF7). So the setters the build calls with a
/// `beard` (0 into each of [`BEARD_ZEROED`], `SetMouthHeight` 0x00803300 and the like: the weight of 0 kept, the movie shown
/// 0) change the editor without asking for another head: the head just built stays until a slider is moved again. The
/// list given back is [`moved`] after those setters, which the host keeps as what its head is made from.
///
/// Left to the host, which composes on the spot where the exe hands a task to a thread: the request and the task made and
/// queued (0x007C1286 to 0x007C133A), the started byte (+0x4) and the hand-over of the composed head once the request is
/// done (0x007C1218 to 0x007C1243), and the dropping of a command whose figure (+0x14 against the paperdoll's +0x58) or
/// generation (+0x8 against +0x2F0) is no longer the paperdoll's (0x007C11FA to 0x007C1374): with no queue no command
/// outlives the state it was made for.
pub fn command_create_morph_execute(
    sliders: &mut [Slider],
    written: &mut std::collections::HashMap<String, String>,
    rg: u8,
    beard: bool,
) -> Vec<(u8, f32)> {
    if beard {
        for (at, s) in sliders.iter_mut().enumerate() {
            if BEARD_ZEROED.contains(&s.id) {
                s.stored = weight(rg, s.id, 0.0);
                s.value = 0.0;
                written.remove(&format!("GUICharGen.AppearanceSliders.{at}.Value"));
            }
        }
    }
    moved(sliders, written)
}

/// A list's entry at a slider's value, "" past its end.
pub fn entry_of(list: &[String], at: f32) -> String {
    list.get(at.round().max(0.0) as usize).cloned().unwrap_or_default()
}

/// The value the Beard slider must exceed to be a beard (`CharGenUpdateBeardMessage` 0x00737050 at 0x0073709C: the float
/// 1e-6 at 0x00B1AB70 compared with the slider's value).
pub const BEARD_THRESHOLD: f32 = 1e-6;

/// The Beard slider's id, whose place `AddAppearanceSlider` 0x00739B10 keeps at +0x114 (the id compared at
/// 0x00739CDD-0x00739CFA) for `CharGenUpdateBeardMessage` 0x00737050 to read.
pub const BEARD_SLIDER: u8 = 0x2A;

/// Whether the head has a beard: the Beard slider's ([`BEARD_SLIDER`]) value, as the movie moved it or as read back, above
/// [`BEARD_THRESHOLD`]; with no Beard slider (`AddAppearanceSlider` 0x00739B10 keeps +0x114 at -1) there is none. This is
/// `GUICharGen::HandleMessage_CharGenUpdateBeardMessage`'s rule (0x00737050: a beard sets groups 5 and 6, Mouth and
/// Jaw / Cheeks, not enabled, none sets them enabled), kept as state read by the groups' `Enabled`
/// (`AppearanceView::beard`) rather than as a message.
pub fn bearded(sliders: &[Slider], moved: &[(u8, f32)]) -> bool {
    let beard = moved
        .iter()
        .find(|(id, _)| *id == BEARD_SLIDER)
        .map(|(_, v)| *v)
        .or_else(|| sliders.iter().find(|s| s.id == BEARD_SLIDER).map(|s| s.value));
    beard.is_some_and(|b| b > BEARD_THRESHOLD)
}

/// The weight a beard's excluded target must exceed, either way, to be taken out (`BuildMorphRecipe` 0x00809980 at 0x00809C1E: the
/// float 0.001 compared with `GetMorphTargetWeight`).
pub const BEARD_TARGET_THRESHOLD: f32 = 0.001;

/// What each make-up colour setter writes: its colour list, the tint slot, the `mml_vTintMaskColours` component and the slider
/// whose stored intensity goes into it: `SetBlushColor` 0x00805AE0 (tint 5, component 2 at 0x00805B4B, intensity slider 0x2F, the
/// float at +0x2B4), `SetEyeShadowColor` (tint 4, component 1, slider 9, +0x21C) and `SetLipColor` 0x00805D00 (tint 1, component
/// 0, slider 0x31, +0x2BC). The slider ids are the ones `GUIPaperdoll::BuildSliderEntries` 0x0080ADA0 makes (0x2F blush, 9 eye shadow, 0x31 lip).
pub const MAKEUP_SETTERS: [(&str, u32, i32, u8); 3] = [
    ("blush_makeup_colors", 5, 2, 0x2F),
    ("eyes_makeup_colors", 4, 1, 9),
    ("lip_makeup_colors", 1, 0, 0x31),
];

/// Whether a beard takes an excluded target out of the head, by the weight it holds (`BuildMorphRecipe` 0x00809980, 0x00809C1E).
pub fn beard_takes_out(held: f32) -> bool {
    held.abs() > BEARD_TARGET_THRESHOLD
}

/// The recipe's beard part's slot: the parts list's entry 3 (`BuildMorphRecipe` 0x00809980 at 0x00809AFF: +0x54 is 3 entries
/// of 0x1C; `SetBeard` 0x008055C0 writes it, `PUSH 0x3` at 0x0080564D).
pub const BEARD_PART: u32 = 3;

/// The components of [`FACIAL_HAIR_WEIGHTS`] the stubble is (`SetStubble` 0x00803F60: bit n of the value into component
/// n + 4, n 0 to 3, 0x00804005 and 0x0080409D).
pub const STUBBLE_COMPONENTS: std::ops::Range<i32> = 4..8;

/// What the recipe's own make-up setters change in it for a man (`MAKEUP_SETTERS`' colour at value 0: the list's first
/// entry, "" for an empty list, into the tint slot, and its mask component [`makeup_strength`] of the slider's stored
/// intensity, `intensity`).
fn makeup_zeroed(lists: &Lists, intensity: &dyn Fn(u8) -> Option<f32>) -> Vec<Edit> {
    let mut edits = Vec::new();
    for (kind, slot, component, slider) in MAKEUP_SETTERS {
        let colour = entry_of(lists(kind), 0.0);
        let strength = makeup_strength(&colour, intensity(slider));
        edits.push(Edit::Tint(slot, colour));
        edits.push(Edit::Value(FACE_NODE, "mml_vTintMaskColours", component, strength));
    }
    edits
}

/// `GUI::GUIPaperdoll::BuildMorphRecipe` (0x00809980), after `ApplySliderValues` (0x00808510, core's [`apply_slider_values`],
/// called first at 0x008099BC with keep true): what the build takes out of and puts in the recipe it hands on.
///
/// - With a beard part in the recipe (`beard_part`, its part [`BEARD_PART`], not empty: the length at +0x14 tested at
///   0x00809B0C), each target of [`BEARDLESS`] whose weight in the recipe (`held`, `GetMorphTargetWeight` 0x007FF610: found
///   by name without case, 0 for none) is above [`BEARD_TARGET_THRESHOLD`] either way ([`beard_takes_out`], 0x00809C1E) is
///   set to 0 through `SetSliderTargetWeight` (0x00807F10, keep false: its mesh's base target, [`slider_base_of`], takes its
///   weight back; the mesh arguments 0, 1, 2 of the table at 0x00809A81 are the targets' `UHM_`, `UEM_`, `ULM_` prefixes).
///   These are the first list given back, in [`BEARDLESS`]' order. The thirteen slider setters before them (0x00809B1D to
///   0x00809BB9, [`BEARD_ZEROED`]) only store the slider, which [`command_create_morph_execute`] keeps.
/// - A man (`GetGender` 0x006A3650 is 1, 0x00809C80) has his make-up set to none: `SetBlushColor` 0x00805AE0,
///   `SetEyeShadowColor` 0x00804D40 and `SetLipColor` 0x00805D00 with 0 ([`MAKEUP_SETTERS`]); a woman has her beard part set
///   to the `beards` list's first entry (`SetBeard` 0x008055C0 with 0: "" where the list is empty).
/// - A woman, or a man whose racial type (`GetRacialType` 0x006A7D90) is an elf's ([`RACIAL_ELF`], the 2 compared at 0x00809CB1), has the stubble set to none
///   (`SetStubble` 0x00803F60 with 0: each of [`STUBBLE_COMPONENTS`] made 0).
///
/// The second list given back is those setters' edits, in the order they are made. The setters' stores into the sliders
/// (+0x1F8 + 4 * id) hold sliders the race and gender has none of ([`sliders`] builds the make-up for a woman only, the beard
/// and stubble for a man, the stubble for no elf), and their queued update is held back by the building byte
/// ([`command_create_morph_execute`]). `lists` is the morph config's lists for the race and gender, `intensity` a slider's
/// stored value (none where the editor has no such slider).
///
/// Left: the copy of the editor's recipe into the caller's (0x00809CDA to 0x00809D16), the host editing its one parsed preset
/// in place; the unused local vector (0x00809AC9, 0x00809D2D); and the empty default read for a parts list shorter than four
/// (0x00809B07), which `ResetMorphEditor` 0x00808040 rules out by sizing the parts to six (0x008080C4).
pub fn build_morph_recipe(
    beard_part: &str,
    held: impl Fn(&str) -> f32,
    male: bool,
    racial_type: i32,
    lists: &Lists,
    intensity: impl Fn(u8) -> Option<f32>,
) -> (Vec<&'static str>, Vec<Edit>) {
    let taken_out = if beard_part.is_empty() {
        Vec::new()
    } else {
        BEARDLESS
            .into_iter()
            .filter(|name| beard_takes_out(held(name)))
            .collect()
    };
    let mut edits = if male {
        makeup_zeroed(lists, &intensity)
    } else {
        vec![Edit::Part(BEARD_PART, entry_of(lists("beards"), 0.0))]
    };
    if !male || racial_type == RACIAL_ELF {
        edits.extend(STUBBLE_COMPONENTS.map(|c| Edit::Value(FACE_NODE, FACIAL_HAIR_WEIGHTS, c, 0.0)));
    }
    (taken_out, edits)
}

/// A make-up colour's mask component: the intensity the editor holds when the tint is not empty, else 0 (`SetBlushColor`
/// 0x00805AE0 at 0x00805B4B, `SetEyeShadowColor`, `SetLipColor` 0x00805D00).
pub fn makeup_strength(colour: &str, intensity: Option<f32>) -> f32 {
    if colour.is_empty() {
        0.0
    } else {
        intensity.unwrap_or(1.0)
    }
}

/// The weight a slider target's mesh base target holds after `SetSliderTargetWeight` (0x00807F10) sets the target to `weight`
/// with keep false: the weight the base held, plus the weight of the NAMED target read by `GetMorphTargetWeight` (0x00807FB6;
/// its name is the argument loaded into EBX at 0x00807F99, not the base's: the base is not doubled) added to it
/// (0x00807FC6), then minus the new weight added (0x00808001).
pub fn slider_base_weight(held_base: f32, old_target: f32, weight: f32) -> f32 {
    held_base + old_target - weight
}

/// The mesh base target a slider target's weight is taken from (`SetSliderTargetWeight` 0x00807F10: UH_UEM_BASa_0 for a
/// UEM_ target, UH_ULM_BASa_0 for ULM_, else UH_UHM_BASa_0: the mesh argument 1, 2, 0 of 0x00807F9D to 0x00807FE1).
pub fn slider_base_of(name: &str) -> &'static str {
    match name.get(..4) {
        Some(m) if m.eq_ignore_ascii_case("UEM_") => "UH_UEM_BASa_0",
        Some(m) if m.eq_ignore_ascii_case("ULM_") => "UH_ULM_BASa_0",
        _ => "UH_UHM_BASa_0",
    }
}

/// The eye shape slider's id: its value is the editor's +0x220 (+0x1F8 + 4 * 0xA), read at 0x00808CC7.
pub const EYE_SHAPE_SLIDER: u8 = 0xA;
/// The nose shape slider's id: its value is the editor's +0x270 (+0x1F8 + 4 * 0x1E), read at 0x00809734.
pub const NOSE_SHAPE_SLIDER: u8 = 0x1E;

/// The weight a slider's value puts on one side's target (`SetSliderTargetWeight` 0x00807F10, 0x00807F38 to 0x00807F71):
/// the positive side takes the value, or 0 where it is below 0; the negative side takes the value negated, or 0 where it is
/// above 0.
pub fn slider_side_weight(value: f32, positive: bool) -> f32 {
    match positive {
        true if value < 0.0 => 0.0,
        true => value,
        false if value > 0.0 => 0.0,
        false => -value,
    }
}

/// `GUI::GUIPaperdoll::ApplySliderValues` (0x00808510): the slider targets' weights, in the order to set them through
/// `SetSliderTargetWeight` (0x00807F10, keep false: the mesh's base target, [`slider_base_of`], takes back the target's old
/// weight and loses the new one, [`slider_base_weight`]). `value` is the value a slider stands at (+0x1F8 + 4 * id), none
/// for one the editor does not hold.
///
/// First every slider target, eye shape and nose shape is set to 0: the preset's own targets with the sliders' taken out
/// (`KeepNonSliderTargets` 0x0080AB30, kept at +0x1E8 and copied back with keep, 0x0080855F), with the shapes zeroed as
/// 0x00808C21 and 0x008096D0 do. Then each slider of [`PAIRS`] puts its value on its two sides ([`slider_side_weight`]), and
/// the eye and nose shape values, cut toward zero (`FISTP` under a truncating control word, 0x00808CE3, 0x00809750), pick
/// shape n - 1 of [`EYE_SHAPES`] (face and lashes) and [`NOSE_SHAPES`] with its weight; 0 picks none.
///
/// The build's call (`BuildMorphRecipe` 0x00809980, 0x008099BC) passes keep true, which sets each target without giving
/// its old weight back to the base (0x00807F9D): the old weight is 0 there, the kept targets having had the sliders' taken
/// out, so the writes here, each made with keep false after the zeroing, end at the same weights.
///
/// Left as they are:
/// - The exe's order (the sliders 0 to 6, the eye shapes, 0xB to 0x1D, the nose shapes, 0x1F to 0x21, and the positive
///   side first for 0xE, 0x10, 0x11, 0x19, 0x1C, 0x1D and 0x20) is not kept: every target is zeroed first, and the weights
///   each target and base end at do not depend on the order.
/// - A shape value below 0 or past the list (the low dword of the `FISTP` taken unsigned, only 0 skipped at 0x00808CF5 and
///   0x00809762) picks none here; the shape sliders are whole numbers from 0 to the list's count
///   (`BuildSliderEntries` 0x0080ADA0), so the game gives no other.
pub fn apply_slider_values(race_gender: u8, value: impl Fn(u8) -> Option<f32>) -> Vec<(&'static str, f32)> {
    let shapes = &EYE_SHAPES[usize::from(race_gender.min(5))];
    let noses = NOSE_SHAPES[usize::from(race_gender.min(5))];
    let mut writes = Vec::new();
    for (_, negative, positive) in &PAIRS {
        writes.extend(negative.iter().chain(positive.iter()).map(|name| (*name, 0.0)));
    }
    for (face, lashes, _) in shapes {
        writes.push((*face, 0.0));
        writes.push((*lashes, 0.0));
    }
    writes.extend(noses.iter().map(|(face, _)| (*face, 0.0)));
    for (id, negative, positive) in &PAIRS {
        let Some(w) = value(*id) else { continue };
        writes.extend(negative.iter().map(|name| (*name, slider_side_weight(w, false))));
        writes.extend(positive.iter().map(|name| (*name, slider_side_weight(w, true))));
    }
    let shape = value(EYE_SHAPE_SLIDER).unwrap_or(0.0).trunc() as usize;
    if let Some((face, lashes, w)) = shape.checked_sub(1).and_then(|i| shapes.get(i)) {
        writes.push((*face, *w));
        writes.push((*lashes, *w));
    }
    let nose = value(NOSE_SHAPE_SLIDER).unwrap_or(0.0).trunc() as usize;
    if let Some((face, w)) = nose.checked_sub(1).and_then(|i| noses.get(i)) {
        writes.push((*face, *w));
    }
    writes
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tattoo list of plain entries whose components are 10, 11, 12, ... by place.
    fn intensity_list(n: usize) -> Vec<TattooEntry> {
        (0..n)
            .map(|i| TattooEntry {
                mask: format!("M{i}"),
                component: 10 + i as i32,
            })
            .collect()
    }

    fn colours() -> Vec<String> {
        vec!["c0".to_owned(), "c1".to_owned()]
    }

    /// Every edit the reset makes on an empty recipe, in its order (0x00808040).
    fn reset_all(colour: &str) -> Vec<Edit> {
        let mut want: Vec<Edit> = TATTOO_TINT_SLOTS
            .iter()
            .map(|s| Edit::Tint(*s, colour.to_owned()))
            .collect();
        for k in 1..=4 {
            for c in 0..4 {
                want.push(Edit::Value(FACE_NODE, TATTOO_PARAMETERS, 4 * k + c, 1.0));
            }
        }
        for (c, v) in [0.08, 0.04, 0.05, 1.0].into_iter().enumerate() {
            want.push(Edit::Value(FACE_NODE, FACIAL_HAIR_COLOUR, c as i32, v));
        }
        want.push(Edit::Value(FACE_NODE, FACIAL_HAIR_WEIGHTS, 4, 0.0));
        want
    }

    /// With no preset file the reset's every write stands: tints 6 to 9 the first tattoo colour, the tattoo vectors 1 to 4
    /// (1, 1, 1, 1), the facial hair colour (0.08, 0.04, 0.05, 1) and the stubble's component 4 at 0; nothing else (the
    /// three base targets added at 0 are erased, 0x00807EEC, so no target is written).
    #[test]
    fn reset_morph_editor_with_no_file_gives_every_write() {
        assert_eq!(reset_morph_editor(None, &colours()), reset_all("c0"));
    }

    /// SetTattooColor(0) at 0x0080812D takes the list's first entry into each of slots 6 to 9; an empty list gives "".
    #[test]
    fn reset_morph_editor_tattoo_colour_is_the_first_entry() {
        let edits = reset_morph_editor(None, &colours());
        for slot in [6, 7, 8, 9] {
            assert!(edits.contains(&Edit::Tint(slot, "c0".into())));
        }
        let none = reset_morph_editor(None, &[]);
        for slot in [6, 7, 8, 9] {
            assert!(none.contains(&Edit::Tint(slot, String::new())));
        }
    }

    /// A tint slot of 6 to 9 the file fills is the file's; one it leaves empty takes the reset's colour.
    #[test]
    fn reset_morph_editor_leaves_the_files_tattoo_tints() {
        let tints: Vec<String> = (0..12)
            .map(|i| {
                if i == 7 {
                    "own".into()
                } else if i == 8 {
                    String::new()
                } else {
                    format!("t{i}")
                }
            })
            .collect();
        let file = PresetHead {
            tints: &tints,
            ..Default::default()
        };
        let edits = reset_morph_editor(Some(&file), &colours());
        let tinted: Vec<u32> = edits
            .iter()
            .filter_map(|e| match e {
                Edit::Tint(s, c) => {
                    assert_eq!(c, "c0");
                    Some(*s)
                }
                _ => None,
            })
            .collect();
        assert_eq!(tinted, vec![8]);
    }

    /// 0x00802AB0 four times: mml_vTattooParameters vectors 1 to 4 to (1, 1, 1, 1); vector 0 untouched. A file with three
    /// vectors keeps 1 and 2 and takes 3 and 4.
    #[test]
    fn reset_morph_editor_tattoo_vectors_one_to_four() {
        let edits = reset_morph_editor(None, &[]);
        let comps: Vec<i32> = edits
            .iter()
            .filter_map(|e| match e {
                Edit::Value(n, p, c, v) if *n == FACE_NODE && *p == TATTOO_PARAMETERS => {
                    assert_eq!(*v, 1.0);
                    Some(*c)
                }
                _ => None,
            })
            .collect();
        assert_eq!(comps, (4..20).collect::<Vec<_>>());
        let vectors = vec![(TATTOO_PARAMETERS.to_owned(), vec![[0.5; 4]; 3])];
        let file = PresetHead {
            face_vectors: &vectors,
            ..Default::default()
        };
        let comps: Vec<i32> = reset_morph_editor(Some(&file), &[])
            .iter()
            .filter_map(|e| match e {
                Edit::Value(_, p, c, _) if *p == TATTOO_PARAMETERS => Some(*c),
                _ => None,
            })
            .collect();
        assert_eq!(comps, (12..20).collect::<Vec<_>>());
    }

    /// The facial hair colour (0x00808445: 0x00B26070, 0x00B26074, 0x00AF88AC, 1) is the reset's only where the file has none.
    #[test]
    fn reset_morph_editor_facial_hair_colour() {
        let edits = reset_morph_editor(None, &[]);
        for (c, v) in RESET_FACIAL_HAIR_COLOUR.into_iter().enumerate() {
            assert!(edits.contains(&Edit::Value(FACE_NODE, FACIAL_HAIR_COLOUR, c as i32, v)));
        }
        assert_eq!(RESET_FACIAL_HAIR_COLOUR, [0.08, 0.04, 0.05, 1.0]);
        let vectors = vec![("G_VFACIALHAIRCOLOUR".to_owned(), vec![[0.2, 0.2, 0.2, 1.0]])];
        let file = PresetHead {
            face_vectors: &vectors,
            ..Default::default()
        };
        assert!(
            !reset_morph_editor(Some(&file), &[])
                .iter()
                .any(|e| matches!(e, Edit::Value(_, p, _, _) if *p == FACIAL_HAIR_COLOUR))
        );
    }

    /// SetMorphMaterialFloat at 0x008084C9: g_vFacialHairWeights' component 4 alone to 0, where the file has no vector 1; a
    /// file with only vector 0 still takes it.
    #[test]
    fn reset_morph_editor_stubble_component_four() {
        let only = |file: Option<&PresetHead>| -> Vec<Edit> {
            reset_morph_editor(file, &[])
                .into_iter()
                .filter(|e| matches!(e, Edit::Value(_, p, _, _) if *p == FACIAL_HAIR_WEIGHTS))
                .collect()
        };
        let want = vec![Edit::Value(
            FACE_NODE,
            FACIAL_HAIR_WEIGHTS,
            RESET_FACIAL_HAIR_COMPONENT,
            0.0,
        )];
        assert_eq!(RESET_FACIAL_HAIR_COMPONENT, 4);
        assert_eq!(only(None), want);
        let one = vec![(FACIAL_HAIR_WEIGHTS.to_owned(), vec![[1.0, 0.0, 0.0, 0.0]])];
        let file = PresetHead {
            face_vectors: &one,
            ..Default::default()
        };
        assert_eq!(only(Some(&file)), want);
        let two = vec![(FACIAL_HAIR_WEIGHTS.to_owned(), vec![[1.0, 0.0, 0.0, 0.0], [1.0; 4]])];
        let file = PresetHead {
            face_vectors: &two,
            ..Default::default()
        };
        assert!(only(Some(&file)).is_empty());
    }

    /// A file that says every value the reset writes keeps them all: the reset adds nothing.
    #[test]
    fn reset_morph_editor_gives_way_to_a_full_file() {
        let tints: Vec<String> = (0..12).map(|i| format!("t{i}")).collect();
        let vectors = vec![
            (TATTOO_PARAMETERS.to_owned(), vec![[0.0; 4]; 5]),
            (FACIAL_HAIR_COLOUR.to_owned(), vec![[0.0; 4]]),
            (FACIAL_HAIR_WEIGHTS.to_owned(), vec![[0.0; 4]; 2]),
        ];
        let file = PresetHead {
            tints: &tints,
            face_vectors: &vectors,
            ..Default::default()
        };
        assert!(reset_morph_editor(Some(&file), &colours()).is_empty());
    }

    /// The reset writes no morph target and no texture: the base targets it sets at 0 with add (0x0080815C, 0x00808198,
    /// 0x008081D4) are erased again within 0.001 of 0, so only tints and material values are left.
    #[test]
    fn reset_morph_editor_writes_no_target_or_texture() {
        assert!(
            reset_morph_editor(None, &colours())
                .iter()
                .all(|e| matches!(e, Edit::Tint(..) | Edit::Value(..)))
        );
    }

    /// 0x00803CC2: a Tattoo value below the threshold writes nothing.
    #[test]
    fn set_tattoo_intensity_below_the_threshold_writes_nothing() {
        let list = intensity_list(3);
        assert_eq!(set_tattoo_intensity(0.0, &list), None);
        assert_eq!(set_tattoo_intensity(TATTOO_WORN_THRESHOLD / 2.0, &list), None);
        assert_eq!(set_tattoo_intensity(-1.0, &list), None);
    }

    /// 0x00803CBF: TEST AH,0x41 lets an equal value through.
    #[test]
    fn set_tattoo_intensity_at_the_threshold_is_worn() {
        let list = intensity_list(3);
        assert_eq!(set_tattoo_intensity(TATTOO_WORN_THRESHOLD, &list), Some(10));
    }

    /// 0x00803CD0, 0x00803CE1: an empty list writes nothing.
    #[test]
    fn set_tattoo_intensity_with_an_empty_list_writes_nothing() {
        assert_eq!(set_tattoo_intensity(1.0, &[]), None);
        assert_eq!(set_tattoo_intensity(5.0, &[]), None);
    }

    /// 0x00803D34: the intensity goes to the entry's component.
    #[test]
    fn set_tattoo_intensity_takes_the_entrys_component() {
        let list = intensity_list(4);
        assert_eq!(set_tattoo_intensity(1.0, &list), Some(11));
        assert_eq!(set_tattoo_intensity(3.0, &list), Some(13));
    }

    /// 0x00803CFC: the place is truncated, not rounded.
    #[test]
    fn set_tattoo_intensity_truncates_the_place() {
        let list = intensity_list(4);
        assert_eq!(set_tattoo_intensity(2.9, &list), Some(12));
        assert_eq!(set_tattoo_intensity(0.6, &list), Some(10));
    }

    /// 0x00803D26: a place at or past the end takes the default entry's component.
    #[test]
    fn set_tattoo_intensity_past_the_end_takes_the_default_component() {
        let list = intensity_list(3);
        assert_eq!(set_tattoo_intensity(3.0, &list), Some(TATTOO_DEFAULT_COMPONENT));
        assert_eq!(set_tattoo_intensity(100.0, &list), Some(TATTOO_DEFAULT_COMPONENT));
    }

    /// 0x00803CBF, 0x00803D0B: NaN goes on and its integer indefinite is entry 0.
    #[test]
    fn set_tattoo_intensity_nan_is_entry_zero() {
        let list = intensity_list(3);
        assert_eq!(set_tattoo_intensity(f32::NAN, &list), Some(10));
        // A value past the 64-bit integers is the indefinite too, and 2^32's low dword is 0.
        assert_eq!(set_tattoo_intensity(1e20, &list), Some(10));
        assert_eq!(set_tattoo_intensity(4_294_967_296.0, &list), Some(10));
    }

    /// A tattoo list: entry 0 none, then mask M1 on component 2, M2 on component 3, M3 on component 1.
    fn tattoos() -> Vec<TattooEntry> {
        [("", 0), ("M1", 2), ("M2", 3), ("M3", 1)]
            .iter()
            .map(|(m, c)| TattooEntry {
                mask: (*m).to_owned(),
                component: *c,
            })
            .collect()
    }

    fn param(component: i32, value: f32) -> Edit {
        Edit::Value(FACE_NODE, TATTOO_PARAMETERS, component, value)
    }

    fn mask(name: &str) -> Edit {
        Edit::Texture(FACE_NODE, TATTOO_MASK, name.to_owned())
    }

    /// 0x00803A06, 0x00803A13: with no tattoo list the value is only kept; nothing is written.
    #[test]
    fn set_tattoo_with_an_empty_list_edits_nothing() {
        assert!(set_tattoo(0.0, 1.0, 1.0, &[]).is_empty());
        assert!(set_tattoo(2.0, 0.0, 0.5, &[]).is_empty());
    }

    /// 0x00803AB9: the old tattoo's component is set to 0 first.
    #[test]
    fn set_tattoo_zeroes_the_old_tattoos_component_first() {
        let edits = set_tattoo(2.0, 1.0, 0.5, &tattoos());
        assert_eq!(edits[0], param(3, 0.0));
        let edits = set_tattoo(3.0, 0.0, 0.5, &tattoos());
        assert_eq!(edits[0], param(1, 0.0));
    }

    /// 0x00803B72: the new tattoo's mask is set, the empty name for entry 0.
    #[test]
    fn set_tattoo_sets_the_new_mask_even_when_empty() {
        assert_eq!(set_tattoo(0.0, 2.0, 0.5, &tattoos())[1], mask("M2"));
        assert_eq!(set_tattoo(2.0, 0.0, 0.5, &tattoos())[1], mask(""));
    }

    /// 0x00803BE5, 0x00803C34: the intensity goes to the new tattoo's component only where its mask is not empty.
    #[test]
    fn set_tattoo_writes_the_intensity_only_with_a_mask() {
        assert_eq!(
            set_tattoo(1.0, 3.0, 0.5, &tattoos()),
            vec![param(2, 0.0), mask("M3"), param(1, 0.5)]
        );
        assert_eq!(set_tattoo(1.0, 0.0, 0.5, &tattoos()), vec![param(2, 0.0), mask("")]);
    }

    /// 0x00803A3C, 0x00803AF8, 0x00803BAD: both places are cut to a whole number, not rounded.
    #[test]
    fn set_tattoo_truncates_the_places() {
        assert_eq!(
            set_tattoo(1.9, 2.9, 0.5, &tattoos()),
            vec![param(2, 0.0), mask("M2"), param(3, 0.5)]
        );
        assert_eq!(set_tattoo(0.6, 0.9, 0.5, &tattoos()), vec![param(0, 0.0), mask("")]);
    }

    /// 0x00803A66, 0x00803B28, 0x00803BD7: a negative place or one past the end is the default entry (no mask, component
    /// 0), by the unsigned comparison.
    #[test]
    fn set_tattoo_out_of_range_is_the_default_entry() {
        assert_eq!(
            set_tattoo(-1.0, 4.0, 0.5, &tattoos()),
            vec![param(TATTOO_DEFAULT_COMPONENT, 0.0), mask("")]
        );
        assert_eq!(
            set_tattoo(100.0, -2.0, 0.5, &tattoos()),
            vec![param(TATTOO_DEFAULT_COMPONENT, 0.0), mask("")]
        );
    }

    /// LoadHeadPresetFile's race rule (0x0080AAF7): a Dalish elf, from the reset's tattoo and intensity, wears the list's
    /// entry 1 (UH_TAT_ED1_0T on component 2) at intensity 1, entry 0's component zeroed first.
    #[test]
    fn set_tattoo_from_the_reset_gives_the_dalish_elf_its_mark() {
        assert!(default_tattoo(RACIAL_ELF, 1));
        let list = tattoo_list(RACIAL_ELF, 1, &[]);
        assert_eq!(
            set_tattoo(RESET_TATTOO, DEFAULT_TATTOO, RESET_TATTOO_INTENSITY, &list),
            vec![param(0, 0.0), mask("UH_TAT_ED1_0T"), param(2, 1.0)]
        );
    }

    /// The same for a dwarf commoner: entry 1 is UH_PMT_001_0T on component 3.
    #[test]
    fn set_tattoo_from_the_reset_gives_the_dwarf_commoner_its_mark() {
        assert!(default_tattoo(RACIAL_DWARF, 2));
        let list = tattoo_list(RACIAL_DWARF, 2, &[]);
        assert_eq!(
            set_tattoo(RESET_TATTOO, DEFAULT_TATTOO, RESET_TATTOO_INTENSITY, &list),
            vec![param(0, 0.0), mask("UH_PMT_001_0T"), param(3, 1.0)]
        );
    }

    /// SetTattoo and SetTattooIntensity (0x00803C80) pick the same entry for a value: the intensity's component is the one
    /// SetTattoo wrote it to.
    #[test]
    fn set_tattoo_and_set_tattoo_intensity_agree_on_the_entry() {
        let list = tattoos();
        for v in [1.0, 1.7, 2.2, 3.99] {
            let edits = set_tattoo(0.0, v, 0.5, &list);
            assert_eq!(edits.last(), Some(&param(set_tattoo_intensity(v, &list).unwrap(), 0.5)));
        }
    }

    /// A tattoo colour list of plain names C0, C1, ... by place.
    fn colors(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("C{i}")).collect()
    }

    /// 0x00804F72: the control word truncates for the FISTP, so the value is cut, not rounded.
    #[test]
    fn set_tattoo_color_cuts_the_value_not_rounds() {
        let list = colors(4);
        assert_eq!(set_tattoo_color(1.6, &list), "C1");
        assert_eq!(set_tattoo_color(2.99, &list), "C2");
    }

    #[test]
    fn set_tattoo_color_a_whole_value_picks_its_entry() {
        let list = colors(4);
        assert_eq!(set_tattoo_color(0.0, &list), "C0");
        assert_eq!(set_tattoo_color(3.0, &list), "C3");
    }

    /// `JNC` 0x00804FC6: at or past the count is `s_default`, the empty name.
    #[test]
    fn set_tattoo_color_past_the_end_is_empty() {
        let list = colors(4);
        assert_eq!(set_tattoo_color(4.0, &list), "");
        assert_eq!(set_tattoo_color(100.0, &list), "");
    }

    /// The low dword of a negative whole number, compared unsigned, is past any count; above -1 the cut is 0.
    #[test]
    fn set_tattoo_color_negative_is_empty_and_above_minus_one_is_the_first() {
        let list = colors(4);
        assert_eq!(set_tattoo_color(-1.0, &list), "");
        assert_eq!(set_tattoo_color(-5.5, &list), "");
        assert_eq!(set_tattoo_color(-0.5, &list), "C0");
    }

    /// The integer indefinite's low dword is 0; 2^32's too.
    #[test]
    fn set_tattoo_color_nan_and_out_of_range_are_entry_zero() {
        let list = colors(4);
        assert_eq!(set_tattoo_color(f32::NAN, &list), "C0");
        assert_eq!(set_tattoo_color(1e20, &list), "C0");
        assert_eq!(set_tattoo_color(-1e20, &list), "C0");
        assert_eq!(set_tattoo_color(4_294_967_296.0, &list), "C0");
    }

    /// 0x00804FAA: an empty list gives `s_default`.
    #[test]
    fn set_tattoo_color_with_an_empty_list_is_empty() {
        assert_eq!(set_tattoo_color(0.0, &[]), "");
        assert_eq!(set_tattoo_color(2.0, &[]), "");
    }

    /// The four writes at +0xA8, +0xC4, +0xE0 and +0xFC of the tints, 0x1C each: slots 6 to 9.
    #[test]
    fn set_tattoo_color_fills_tint_slots_six_to_nine() {
        let offsets = [0xA8u32, 0xC4, 0xE0, 0xFC];
        let slots: Vec<u32> = offsets.iter().map(|o| o / 0x1C).collect();
        assert_eq!(TATTOO_TINT_SLOTS.to_vec(), slots);
    }

    /// `BuildMorphRecipe` 0x00809980 (0x00809C1E): only a target holding more than 0.001 either way is taken out by a beard.
    #[test]
    fn build_morph_recipe_takes_out_a_beards_targets_above_the_threshold() {
        assert!(beard_takes_out(0.002));
        assert!(beard_takes_out(-0.002));
        assert!(!beard_takes_out(0.001));
        assert!(!beard_takes_out(0.0));
    }

    /// `SetBlushColor` 0x00805AE0 and its two siblings: a non-empty tint takes the stored intensity into the mask, an empty one 0.
    #[test]
    fn set_blush_color_writes_the_stored_intensity_for_a_tint() {
        assert_eq!(makeup_strength("red", Some(0.4)), 0.4);
        assert_eq!(makeup_strength("", Some(0.4)), 0.0);
    }

    /// Fixture: slider weights, exact in binary.
    const FIRST_WEIGHT: f32 = 0.25;
    /// Fixture: a second slider's weight.
    const SECOND_WEIGHT: f32 = 0.5;
    /// Fixture: the first slider set again.
    const AGAIN_WEIGHT: f32 = 0.75;
    /// `GUIPaperdoll::SetSliderTargetWeight` 0x00807F10 (keep false, 0x00807F94): the base takes back the named target's old
    /// weight and loses the new one; two sliders in a row leave the base at minus the sum of the targets now held.
    #[test]
    fn set_slider_target_weight_leaves_the_base_at_minus_the_targets_held() {
        let (first, second) = (FIRST_WEIGHT, SECOND_WEIGHT);
        let base = slider_base_weight(0.0, 0.0, first);
        assert_eq!(base, -first);
        let base = slider_base_weight(base, 0.0, second);
        assert_eq!(base, -(first + second));
        // The first target set again: its old weight comes back to the base before the new one goes.
        let again = AGAIN_WEIGHT;
        assert_eq!(slider_base_weight(base, first, again), -(again + second));
    }

    /// The models a run of slider writes leaves, from `start`, each write as `SetSliderTargetWeight` 0x00807F10 makes it
    /// with keep false: the base takes back the target's old weight and loses the new one, then the target is set.
    fn run_writes(start: &[(&str, f32)], writes: &[(&str, f32)]) -> Vec<(String, f32)> {
        let mut models: Vec<(String, f32)> = start.iter().map(|(n, w)| ((*n).to_owned(), *w)).collect();
        let get = |m: &Vec<(String, f32)>, name: &str| m.iter().find(|(n, _)| n == name).map_or(0.0, |(_, w)| *w);
        let set = |m: &mut Vec<(String, f32)>, name: &str, w: f32| match m.iter_mut().find(|(n, _)| n == name) {
            Some(e) => e.1 = w,
            None => m.push((name.to_owned(), w)),
        };
        for (name, w) in writes {
            let base = slider_base_of(name);
            let (old, held) = (get(&models, name), get(&models, base));
            set(&mut models, base, slider_base_weight(held, old, *w));
            set(&mut models, name, *w);
        }
        models
    }

    /// The weight a run of writes leaves on `name`.
    fn weight_of(models: &[(String, f32)], name: &str) -> f32 {
        models.iter().find(|(n, _)| n == name).map_or(0.0, |(_, w)| *w)
    }

    /// The writes 0x00808510 makes for a human man (race and gender 0) with the given values, none for every other slider.
    fn applied(values: &[(u8, f32)]) -> Vec<(String, f32)> {
        applied_for(0, &[], values)
    }

    fn applied_for(rg: u8, start: &[(&str, f32)], values: &[(u8, f32)]) -> Vec<(String, f32)> {
        let writes = apply_slider_values(rg, |id| values.iter().find(|(i, _)| *i == id).map(|(_, v)| *v));
        run_writes(start, &writes)
    }

    /// `SetSliderTargetWeight` 0x00807F10 (0x00807F38 to 0x00807F71): a positive value goes onto the positive side and the
    /// negative side takes 0; slider 0's positive side is UH_MTH_14a_0, its negative UH_MTH_05a_0 (0x00808564, 0x008085AE).
    #[test]
    fn apply_slider_values_puts_a_positive_value_on_the_positive_side() {
        assert_eq!(slider_side_weight(0.5, true), 0.5);
        assert_eq!(slider_side_weight(0.5, false), 0.0);
        let m = applied(&[(0, 0.5)]);
        assert_eq!(weight_of(&m, "UH_MTH_14a_0"), 0.5);
        assert_eq!(weight_of(&m, "UH_MTH_05a_0"), 0.0);
    }

    /// A negative value goes, made positive, onto the negative side; the positive side takes 0.
    #[test]
    fn apply_slider_values_puts_a_negative_value_made_positive_on_the_negative_side() {
        assert_eq!(slider_side_weight(-0.5, false), 0.5);
        assert_eq!(slider_side_weight(-0.5, true), 0.0);
        let m = applied(&[(0, -0.5)]);
        assert_eq!(weight_of(&m, "UH_MTH_05a_0"), 0.5);
        assert_eq!(weight_of(&m, "UH_MTH_14a_0"), 0.0);
    }

    /// The sliders 0x00808510 reads, by their offsets into the values (4 * id): 0 to 6, 0xB to 0x1D and 0x1F to 0x21, the
    /// cheek's 0xD (0x00808EBA) and 0xF (0x00808F6C) with a positive side alone; each moves its PAIRS targets.
    #[test]
    fn apply_slider_values_reads_each_slider_by_its_id() {
        let ids: Vec<u8> = PAIRS.iter().map(|(id, _, _)| *id).collect();
        let want: Vec<u8> = (0..=6).chain(0xB..=0x1D).chain(0x1F..=0x21).collect();
        assert_eq!(ids, want);
        let only_positive: Vec<(u8, &[&str])> = PAIRS
            .iter()
            .filter(|(_, n, _)| n.is_empty())
            .map(|(id, _, p)| (*id, *p))
            .collect();
        assert_eq!(
            only_positive,
            vec![(0xD, &["UH_CHK_07a_0"][..]), (0xF, &["UH_CHK_04a_0"][..])]
        );
        let values: Vec<(u8, f32)> = PAIRS.iter().map(|(id, _, _)| (*id, f32::from(*id) + 1.0)).collect();
        let m = applied(&values);
        for (id, negative, positive) in &PAIRS {
            for name in *positive {
                assert_eq!(weight_of(&m, name), f32::from(*id) + 1.0, "{name}");
            }
            for name in *negative {
                assert_eq!(weight_of(&m, name), 0.0, "{name}");
            }
        }
    }

    /// The eye sliders (4 to 6) move the face's, the eyes' and the lashes' target alike, each against its own mesh's base
    /// (mesh 0, 1, 2 at 0x00808774 to 0x00808837).
    #[test]
    fn apply_slider_values_moves_the_eye_sliders_on_all_three_meshes() {
        let m = applied(&[(4, 0.5)]);
        for name in ["UHM_EYE_08a_0", "UEM_EYE_08a_0", "ULM_EYE_08a_0"] {
            assert_eq!(weight_of(&m, name), 0.5, "{name}");
        }
        for base in ["UH_UHM_BASa_0", "UH_UEM_BASa_0", "UH_ULM_BASa_0"] {
            assert_eq!(weight_of(&m, base), -0.5, "{base}");
        }
    }

    /// Each target set lowers its mesh's base by its weight, the base having taken its old weight back first: the base ends
    /// at its start, plus the old weights of the targets set, less their new ones.
    #[test]
    fn apply_slider_values_keeps_the_base_at_minus_the_targets_set() {
        let start = [("UH_UHM_BASa_0", 1.0), ("UH_MTH_05a_0", 0.75)];
        let m = applied_for(0, &start, &[(0, 0.25), (1, -0.5)]);
        assert_eq!(weight_of(&m, "UH_MTH_14a_0"), 0.25);
        assert_eq!(weight_of(&m, "UH_MTH_08a_0"), 0.5);
        assert_eq!(weight_of(&m, "UH_UHM_BASa_0"), 1.0 + 0.75 - 0.25 - 0.5);
    }

    /// Every eye shape is set to 0 (0x00808C21), then the value n picks shape n - 1's face and lashes targets with its
    /// weight (0x00808D3F).
    #[test]
    fn apply_slider_values_sets_the_chosen_eye_shape() {
        let [first, second, ..] = EYE_SHAPES[0];
        let start = [(first.0, 0.5), (first.1, 0.5)];
        let m = applied_for(0, &start, &[(EYE_SHAPE_SLIDER, 2.0)]);
        assert_eq!(weight_of(&m, first.0), 0.0);
        assert_eq!(weight_of(&m, first.1), 0.0);
        assert_eq!(weight_of(&m, second.0), second.2);
        assert_eq!(weight_of(&m, second.1), second.2);
    }

    /// Every nose shape of the race and gender (`GetNoseShapeCount` 0x007FE610) is set to 0 (0x008096D0), then the value n
    /// picks shape n - 1 with its weight (0x00809792).
    #[test]
    fn apply_slider_values_sets_the_chosen_nose_shape() {
        let noses = NOSE_SHAPES[1];
        assert_eq!(noses.len(), get_nose_shape_count(1));
        let start = [(noses[0].0, 0.5)];
        let m = applied_for(1, &start, &[(NOSE_SHAPE_SLIDER, 3.0)]);
        assert_eq!(weight_of(&m, noses[0].0), 0.0);
        assert_eq!(weight_of(&m, noses[2].0), noses[2].1);
    }

    /// The shape values are cut toward zero, not rounded (`FISTP` under a truncating control word, 0x00808CE3): 1.9 picks
    /// the first shape, 0.9 none.
    #[test]
    fn apply_slider_values_cuts_the_shape_values() {
        let first = EYE_SHAPES[0][0];
        let m = applied(&[(EYE_SHAPE_SLIDER, 1.9)]);
        assert_eq!(weight_of(&m, first.0), first.2);
        assert_eq!(weight_of(&m, EYE_SHAPES[0][1].0), 0.0);
        let m = applied(&[(EYE_SHAPE_SLIDER, 0.9), (NOSE_SHAPE_SLIDER, 0.9)]);
        for (face, lashes, _) in &EYE_SHAPES[0] {
            assert_eq!(weight_of(&m, face), 0.0);
            assert_eq!(weight_of(&m, lashes), 0.0);
        }
        for (face, _) in NOSE_SHAPES[0] {
            assert_eq!(weight_of(&m, face), 0.0);
        }
    }

    /// With keep, the recipe starts from the preset's own targets, the sliders' taken out (`KeepNonSliderTargets`
    /// 0x0080AB30): a preset holding a slider target composes the same head as one that never held it.
    #[test]
    fn apply_slider_values_takes_the_presets_slider_targets_out() {
        let held = [("UH_UHM_BASa_0", -0.3), ("UH_MTH_14a_0", 0.3)];
        let values = [(0, -0.5), (EYE_SHAPE_SLIDER, 1.0)];
        let from_held = applied_for(0, &held, &values);
        let from_clean = applied_for(0, &[], &values);
        for (name, w) in &from_clean {
            assert_eq!(weight_of(&from_held, name), *w, "{name}");
        }
        assert_eq!(weight_of(&from_held, "UH_MTH_14a_0"), 0.0);
    }

    /// `KeepNonSliderTargets` 0x0080AB30: `ApplySliderValues` with every value 0 (the 200 bytes cleared at 0x0080AB4B) and
    /// keep false (0x0080AB53), from a preset's targets `start`.
    fn kept(rg: u8, start: &[(&str, f32)]) -> Vec<(String, f32)> {
        let zeros: Vec<(u8, f32)> = PAIRS
            .iter()
            .map(|(id, _, _)| (*id, 0.0))
            .chain([(EYE_SHAPE_SLIDER, 0.0), (NOSE_SHAPE_SLIDER, 0.0)])
            .collect();
        applied_for(rg, start, &zeros)
    }

    #[test]
    fn keep_non_slider_targets_sets_every_slider_target_to_zero() {
        let start: Vec<(&str, f32)> = PAIRS
            .iter()
            .flat_map(|(_, n, p)| n.iter().chain(p.iter()))
            .map(|name| (*name, 0.5))
            .collect();
        let m = kept(0, &start);
        for (name, _) in &start {
            assert_eq!(weight_of(&m, name), 0.0, "{name}");
        }
    }

    #[test]
    fn keep_non_slider_targets_sets_every_eye_and_nose_shape_to_zero() {
        for rg in 0..6u8 {
            let mut start: Vec<(&str, f32)> = Vec::new();
            for (face, lashes, _) in &EYE_SHAPES[usize::from(rg)] {
                start.push((*face, 0.5));
                start.push((*lashes, 0.5));
            }
            for (face, _) in NOSE_SHAPES[usize::from(rg)] {
                start.push((*face, 0.5));
            }
            let m = kept(rg, &start);
            for (name, _) in &start {
                assert_eq!(weight_of(&m, name), 0.0, "{rg} {name}");
            }
            // A shape value of 0 picks no shape: none is given its weight.
            let clean = kept(rg, &[]);
            for (name, _) in &start {
                assert_eq!(weight_of(&clean, name), 0.0, "{rg} {name}");
            }
        }
    }

    #[test]
    fn keep_non_slider_targets_gives_the_slider_weights_back_to_their_bases() {
        let start = [
            ("UH_UHM_BASa_0", 1.0),
            ("UH_UEM_BASa_0", 2.0),
            ("UH_ULM_BASa_0", 3.0),
            ("UH_MTH_14a_0", 0.25),
            ("UHM_EYE_08a_0", 0.5),
            ("UEM_EYE_08a_0", 0.125),
            ("ULM_EYE_08a_0", 0.75),
        ];
        let m = kept(0, &start);
        assert_eq!(weight_of(&m, "UH_UHM_BASa_0"), 1.0 + 0.25 + 0.5);
        assert_eq!(weight_of(&m, "UH_UEM_BASa_0"), 2.0 + 0.125);
        assert_eq!(weight_of(&m, "UH_ULM_BASa_0"), 3.0 + 0.75);
    }

    #[test]
    fn keep_non_slider_targets_leaves_the_presets_other_targets() {
        let start = [("UH_HED_01a_0", 0.4), ("UH_MTH_14a_0", 0.25)];
        let m = kept(0, &start);
        assert_eq!(weight_of(&m, "UH_HED_01a_0"), 0.4);
    }

    /// The build after the keep: `ApplySliderValues` with keep true copies the kept targets back (0x0080855F) and writes
    /// with `SetSliderTargetWeight` keep true, which skips the give-back (0x00807F9D) but lowers the base by the new weight
    /// (0x00808001). That is the head Paragon makes by writing with keep false from the preset itself.
    #[test]
    fn keep_non_slider_targets_then_a_keep_true_build_makes_the_head_of_a_clean_preset() {
        let start = [("UH_UHM_BASa_0", -0.3), ("UH_MTH_14a_0", 0.3), ("UH_HED_01a_0", 0.4)];
        let values = [(0, -0.5), (1, 0.25), (EYE_SHAPE_SLIDER, 2.0)];
        let mut exe = kept(0, &start);
        let writes = apply_slider_values(0, |id| values.iter().find(|(i, _)| *i == id).map(|(_, v)| *v));
        for (name, w) in &writes {
            let base = slider_base_of(name);
            let held = weight_of(&exe, base);
            match exe.iter_mut().find(|e| e.0 == base) {
                Some(e) => e.1 = held - w,
                None => exe.push((base.to_owned(), -w)),
            }
            match exe.iter_mut().find(|e| e.0 == *name) {
                Some(e) => e.1 = *w,
                None => exe.push(((*name).to_owned(), *w)),
            }
        }
        let paragon = applied_for(0, &start, &values);
        for (name, w) in &paragon {
            assert!((weight_of(&exe, name) - w).abs() < 1e-6, "{name}");
        }
        for (name, w) in &exe {
            assert!((weight_of(&paragon, name) - w).abs() < 1e-6, "{name}");
        }
        assert_eq!(weight_of(&exe, "UH_HED_01a_0"), 0.4);
        assert_eq!(weight_of(&exe, "UH_MTH_14a_0"), 0.0);
    }

    /// A morph config's lists as daolib-sys's `MorphConfig` keeps them: by kind, the race and gender for the lists kept per
    /// race (none for a list for all), the entries.
    struct Config {
        lists: Vec<(String, Option<u8>, Vec<String>)>,
    }

    impl Config {
        /// The lists bound to a race and gender, as the host binds `MorphConfig::list`.
        fn lists<'a>(&'a self, rg: u8) -> impl Fn(&str) -> &'a [String] + 'a {
            move |kind| {
                self.lists
                    .iter()
                    .find(|(k, g, _)| k == kind && g.is_none_or(|g| g == rg))
                    .map_or(&[], |(_, _, names)| names.as_slice())
            }
        }
    }

    fn config() -> Config {
        let names = |n: usize| (0..n).map(|i| format!("e{i}")).collect::<Vec<_>>();
        let mut lists = Vec::new();
        for rg in 0..6u8 {
            lists.push(("heads".to_owned(), Some(rg), names(9)));
            lists.push(("hairs".to_owned(), Some(rg), names(19)));
            let beards = if rg == 0 || rg == 2 { 7 } else { 1 };
            // A race with no beards has no list (chargenmorphcfg.xml has none for women and elves): not one empty entry.
            lists.push(("beards".to_owned(), Some(rg), names(beards - usize::from(beards == 1))));
        }
        for (kind, n) in [
            ("hair_colors", 9),
            ("skin_colors", 7),
            ("eyes_colors", 11),
            ("eyes_makeup_colors", 31),
            ("blush_makeup_colors", 25),
            ("lip_makeup_colors", 25),
            ("brow_stubble_colors", 9),
            ("tattoo_colors", 15),
            ("tattoos", 9),
            ("skins", 6),
        ] {
            lists.push((kind.to_owned(), None, names(n)));
        }
        Config { lists }
    }

    /// The sliders of a race, gender and background, from the fixture config, no preset, the Preset slider at `at`.
    fn built(c: &Config, race: i32, gender: i32, background: i32, at: f32) -> Vec<Slider> {
        let label = |id: u32| id.to_string();
        sliders(
            &c.lists(race_gender(race, gender)),
            race,
            gender,
            background,
            None,
            &[],
            at,
            &label,
        )
    }

    /// The counts the game showed (Eluvian, 2026-10-22): 51 sliders for a human male, 55 for a female, 49 for an elf male
    /// (no beard, no stubble), the labels that pair with them.
    #[test]
    fn the_sets_by_race_and_gender() {
        let c = config();
        let human_male = built(&c, 3, 1, 5, 0.0);
        assert_eq!(human_male.len(), 51);
        assert_eq!(human_male[7].name, "374705"); // Beard
        assert_eq!(human_male[8].name, "374706"); // Hair / Beard Color
        assert!((human_male[3].max - 8.001).abs() < 1e-5);
        assert_eq!(built(&c, 3, 2, 5, 0.0).len(), 55);
        let elf = built(&c, 2, 1, 3, 0.0);
        assert_eq!(elf.len(), 49);
        assert_eq!(elf[7].name, "374707"); // Hair Color
        assert_eq!(elf[9].name, "374711"); // Eyebrow Color
        assert_eq!(built(&c, 1, 1, 4, 0.0).len(), 51);
        // The tattoo slider runs to its list's count less 0.999: a Dalish elf's 17 entries, not the config's 9.
        let dalish = built(&c, 2, 1, 1, 0.0);
        assert!((dalish[3].max - 16.001).abs() < 1e-4);
    }

    /// `GetPortraitExpressionMax` (0x007FDC90) loads the float at 0x00B24D94, 0.13333334, whatever the paperdoll holds;
    /// `BuildSliderEntries` (0x0080ADA0) makes it the top of the portrait expression slider (0x39, built at 0x0080C372)
    /// for every race, gender and background, the slider running up from 0.
    #[test]
    fn get_portrait_expression_max_tops_the_expression_slider() {
        assert_eq!(EXPRESSION_MAX, 0.133_333_34_f32);
        let c = config();
        for (race, gender, background) in [(3, 1, 5), (3, 2, 5), (2, 1, 1), (2, 2, 3), (1, 1, 4), (1, 2, 2)] {
            let built = built(&c, race, gender, background, 0.0);
            let expression = built
                .iter()
                .find(|s| s.id == 0x39)
                .expect("the expression slider is built");
            assert_eq!(
                expression.max, EXPRESSION_MAX,
                "race {race} gender {gender} background {background}"
            );
            assert_eq!(expression.min, 0.0);
            assert!(!expression.integral);
            assert_eq!(expression.group, 8);
        }
    }

    /// `GetTattooCount` (0x007FF970) counts every entry of the hero's tattoo list, its none entry too, and the Tattoo
    /// slider (0x22) runs to that count less 0.999 (0x0080BC0F): a human's 9 give 8.001, a dwarf noble's 5 give 4.001, and
    /// a hero with nothing of their own takes 1 + 4 for each of the config's 9 masks, 37, giving 36.001.
    #[test]
    fn get_tattoo_count_counts_every_entry_of_the_list() {
        let c = config();
        let top = |race: i32, background: i32| {
            built(&c, race, 1, background, 0.0)
                .iter()
                .find(|s| s.id == 0x22)
                .unwrap()
                .max
        };
        for (race, background, count) in [(3, 5, 9.0f32), (1, 5, 5.0), (1, 4, 37.0)] {
            assert!(
                (top(race, background) - (count - 0.999)).abs() < 1e-4,
                "race {race} background {background}"
            );
        }
    }

    /// `GetTattooCount` (0x007FF970) is 0 only for a list never built (a null begin, 0x007FF976). The sliders' list is
    /// built for every hero (0x00804390) before it is counted, so the count is never 0: a hero with nothing of their own
    /// and no tattoos in the config still has the none entry, plus the four of the empty first entry the config's `Load`
    /// (0x00802290) gives every list: 5, the slider's top 4.001, not the -0.999 of an unbuilt list.
    #[test]
    fn get_tattoo_count_is_zero_only_for_a_list_never_built() {
        let mut c = config();
        // What `Load` leaves of a config with no tattoos read: the list's one empty entry (0x008024B4 to 0x00802810).
        for (kind, _, names) in &mut c.lists {
            if kind == "tattoos" {
                *names = vec![String::new()];
            }
        }
        let s = built(&c, 1, 1, 4, 0.0);
        let tattoo = s.iter().find(|s| s.id == 0x22).unwrap();
        assert!((tattoo.max - 4.001).abs() < 1e-5);
    }

    /// `LoadHeadPreset` 0x0080AC50 keeps the slider's value as given (+0x298 at 0x0080ACA8), which `GetHeadPreset`
    /// (0x007FDBF0) reads back: the Preset slider stands at 1.7, not 2 or 1.
    #[test]
    fn load_head_preset_keeps_the_value_unrounded() {
        let s = built(&config(), 3, 1, 5, 1.7);
        let p = s.iter().find(|s| s.id == 0x28).unwrap();
        assert_eq!(p.stored, 1.7);
        assert_eq!(p.value, 1.7);
    }

    /// `AddAppearanceSlider` 0x00739B10: an id with no definition built for the hero (0x0080ADA0) adds no slider (the loop
    /// runs out to 0x00739D00): no beard or stubble for a woman, no make-up for a man, neither beard nor stubble for an
    /// elf man (no beards list), and never 0x37 (added at 0x0073A43C, never built).
    #[test]
    fn add_appearance_slider_adds_no_slider_for_an_id_with_no_definition() {
        let c = config();
        let has = |s: &[Slider], id: u8| s.iter().any(|s| s.id == id);
        let human_male = built(&c, 3, 1, 5, 0.0);
        let human_female = built(&c, 3, 2, 5, 0.0);
        let elf_male = built(&c, 2, 1, 3, 0.0);
        for id in [0x2E, 0x2F, 0x30, 0x31, 8, 9] {
            assert!(!has(&human_male, id), "a man has no make-up slider {id:#x}");
            assert!(has(&human_female, id), "a woman has the make-up slider {id:#x}");
        }
        assert!(has(&human_male, 0x2A) && has(&human_male, 0x26));
        assert!(!has(&human_female, 0x2A) && !has(&human_female, 0x26));
        assert!(!has(&elf_male, 0x2A) && !has(&elf_male, 0x26));
        for s in [&human_male, &human_female, &elf_male] {
            assert!(!has(s, 0x37));
        }
    }

    /// A built slider by its id.
    fn entry(s: &[Slider], id: u8) -> &Slider {
        s.iter()
            .find(|s| s.id == id)
            .unwrap_or_else(|| panic!("slider {id:#x} is built"))
    }

    /// A built slider's (label, min, max, integral).
    fn spec(s: &[Slider], id: u8) -> (String, f32, f32, bool) {
        let e = entry(s, id);
        (e.name.clone(), e.min, e.max, e.integral)
    }

    /// The heroes of every race and gender, with a background each.
    const HEROES: [(i32, i32, i32); 6] = [(3, 1, 5), (3, 2, 5), (2, 1, 3), (2, 2, 1), (1, 1, 4), (1, 2, 2)];

    /// 0x0080ADD1 to 0x0080BC08: the morph sliders run -1 (the float at 0x00AE2E00) to 1, not whole numbers, each with its
    /// own label, whatever the hero.
    #[test]
    fn build_slider_entries_morph_sliders_run_minus_one_to_one() {
        let c = config();
        let morphs: [(u8, u32); 25] = [
            (0, 374732),
            (1, 374733),
            (2, 374734),
            (3, 374735),
            (4, 374716),
            (5, 374717),
            (6, 374714),
            (0xB, 374737),
            (0xC, 374739),
            (0xE, 374741),
            (0x10, 374719),
            (0x11, 374720),
            (0x12, 374742),
            (0x13, 374743),
            (0x14, 374744),
            (0x15, 374745),
            (0x16, 374727),
            (0x17, 374728),
            (0x18, 374725),
            (0x19, 374724),
            (0x1A, 374729),
            (0x1B, 374723),
            (0x1C, 374730),
            (0x1D, 374726),
            (0x1F, 374747),
        ];
        for (race, gender, background) in HEROES {
            let s = built(&c, race, gender, background, 0.0);
            for (id, label) in morphs.into_iter().chain([(0x20, 374748), (0x21, 374749)]) {
                assert_eq!(spec(&s, id), (label.to_string(), -1.0, 1.0, false), "slider {id:#x}");
            }
        }
    }

    /// FLDZ at 0x0080B2F4 and 0x0080B3CE: Cheek Shallow/Full (0xD) and Cheek Width (0xF) run 0 to 1, not -1.
    #[test]
    fn build_slider_entries_cheek_width_and_fullness_run_zero_to_one() {
        let s = built(&config(), 3, 1, 5, 0.0);
        assert_eq!(spec(&s, 0xD), ("374740".into(), 0.0, 1.0, false));
        assert_eq!(spec(&s, 0xF), ("374738".into(), 0.0, 1.0, false));
    }

    /// 0x0080AFA3: Eye Shape (0xA) runs 0 to 4 (the float at 0x00ADEF1C), whole numbers.
    #[test]
    fn build_slider_entries_eye_shape_runs_zero_to_four() {
        for (race, gender, background) in HEROES {
            let s = built(&config(), race, gender, background, 0.0);
            assert_eq!(spec(&s, 0xA), ("374713".into(), 0.0, 4.0, true));
        }
    }

    /// 0x0080B6BF: Nose Shape (0x1E) runs 0 to the race and gender's nose shape count itself (`GetNoseShapeCount`
    /// 0x007FE610), with no 1 taken off as the list sliders have.
    #[test]
    fn build_slider_entries_nose_shape_runs_to_the_shape_count() {
        for (race, gender, background) in HEROES {
            let s = built(&config(), race, gender, background, 0.0);
            let count = get_nose_shape_count(race_gender(race, gender)) as f32;
            assert!(count > 0.0);
            assert_eq!(spec(&s, 0x1E), ("374722".into(), 0.0, count, true));
        }
    }

    /// 0x0080B1CF and the like: a list slider runs 0 to its config list's count less 1, whole numbers: each list's own,
    /// the preset's and the hair's the race and gender's.
    #[test]
    fn build_slider_entries_list_sliders_run_to_their_lists_last_entry() {
        let mut c = config();
        // The human female's heads and hairs made different from every other race and gender's.
        for (kind, rg, names) in &mut c.lists {
            if *rg == Some(race_gender(3, 2)) && (kind == "heads" || kind == "hairs") {
                names.truncate(if kind == "heads" { 4 } else { 3 });
            }
        }
        let s = built(&c, 3, 2, 5, 0.0);
        for (id, label, top) in [
            (7, "374718", 10.0),
            (0x23, "374702", 14.0),
            (0x28, "", 3.0),
            (0x29, "374704", 2.0),
            (0x2B, "374707", 8.0),
            (0x27, "374711", 8.0),
            (0x2C, "374693", 5.0),
            (0x2D, "374694", 6.0),
        ] {
            assert_eq!(spec(&s, id), (label.to_owned(), 0.0, top, true), "slider {id:#x}");
        }
        let male = built(&c, 3, 1, 5, 0.0);
        assert_eq!(entry(&male, 0x28).max, 8.0);
        assert_eq!(entry(&male, 0x29).max, 18.0);
    }

    /// 0x0080BD94: Tattoo Intensity (0x24) runs 0.4 (the float at 0x00B169EC) to 1, not whole numbers.
    #[test]
    fn build_slider_entries_tattoo_intensity_runs_from_four_tenths() {
        for (race, gender, background) in HEROES {
            let s = built(&config(), race, gender, background, 0.0);
            assert_eq!(spec(&s, 0x24), ("374703".into(), 0.4, 1.0, false));
        }
    }

    /// 0x0080BE18: Eyebrows (0x25) runs -1 to 3 (0x00AE7130), whole numbers.
    #[test]
    fn build_slider_entries_eyebrows_run_minus_one_to_three() {
        for (race, gender, background) in HEROES {
            let s = built(&config(), race, gender, background, 0.0);
            assert_eq!(spec(&s, 0x25), ("374708".into(), -1.0, 3.0, true));
        }
    }

    /// 0x0080C043 to 0x0080C35B: the portrait's camera sliders run their fixed ranges, not whole numbers; the backdrop 1 to
    /// 20, whole numbers.
    #[test]
    fn build_slider_entries_portrait_ranges() {
        let s = built(&config(), 3, 2, 5, 0.0);
        assert_eq!(spec(&s, 0x32), ("374751".into(), -30.0, 30.0, false));
        assert_eq!(spec(&s, 0x33), ("374752".into(), -45.0, 45.0, false));
        assert_eq!(spec(&s, 0x34), ("374753".into(), 0.5, 0.72, false));
        assert_eq!(spec(&s, 0x35), ("374754".into(), -0.036, 0.036, false));
        assert_eq!(spec(&s, 0x36), ("374755".into(), -0.02, 0.1, false));
        assert_eq!(spec(&s, 0x38), ("374756".into(), 1.0, 20.0, true));
    }

    /// 0x0080C49E: a man whose race and gender has beards gets the Beard slider, 0 to the beards' count less 1, and the
    /// hair colour is labelled Hair / Beard Color (374706).
    #[test]
    fn build_slider_entries_a_man_with_beards_gets_the_beard() {
        let c = config();
        for (race, background) in [(3, 5), (1, 4)] {
            let s = built(&c, race, 1, background, 0.0);
            assert_eq!(spec(&s, 0x2A), ("374705".into(), 0.0, 6.0, true));
            assert_eq!(entry(&s, 0x2B).name, "374706");
        }
    }

    /// 0x0080C435 / 0x0080C453: a man whose race and gender's beards list is empty gets no Beard slider, and the hair colour
    /// is labelled Hair Color (374707), whatever his race.
    #[test]
    fn build_slider_entries_a_man_with_no_beards_gets_no_beard() {
        let mut c = config();
        for (kind, rg, names) in &mut c.lists {
            if kind == "beards" && *rg == Some(race_gender(1, 1)) {
                names.clear();
            }
        }
        for (race, background) in [(1, 4), (2, 3)] {
            let s = built(&c, race, 1, background, 0.0);
            assert!(!s.iter().any(|s| s.id == 0x2A), "race {race}");
            assert_eq!(entry(&s, 0x2B).name, "374707");
        }
        // The dwarf without beards still takes the stubble: the two choices are apart.
        assert_eq!(entry(&built(&c, 1, 1, 4, 0.0), 0x26).max, 15.0);
    }

    /// 0x0080C6C4: a man of any race but the elf gets Stubble (0x26), 0 to 15, whole numbers, and the eyebrow colour is
    /// labelled Eyebrow / Stubble Color (374710).
    #[test]
    fn build_slider_entries_a_man_not_an_elf_gets_the_stubble() {
        for (race, background) in [(3, 5), (1, 4), (1, 2)] {
            let s = built(&config(), race, 1, background, 0.0);
            assert_eq!(spec(&s, 0x26), ("374709".into(), 0.0, 15.0, true));
            assert_eq!(entry(&s, 0x27).name, "374710");
        }
    }

    /// 0x0080C7FB: an elf man (racial type 2) gets no Stubble, and the eyebrow colour is labelled Eyebrow Color (374711),
    /// even with a beards list.
    #[test]
    fn build_slider_entries_an_elf_man_gets_no_stubble() {
        let mut c = config();
        for (kind, rg, names) in &mut c.lists {
            if kind == "beards" && *rg == Some(race_gender(2, 1)) {
                *names = vec!["b0".into(), "b1".into()];
            }
        }
        for background in [1, 3] {
            let s = built(&c, 2, 1, background, 0.0);
            assert!(!s.iter().any(|s| s.id == 0x26));
            assert_eq!(entry(&s, 0x27).name, "374711");
            assert_eq!(entry(&s, 0x2A).max, 1.0);
        }
    }

    /// 0x0080C40E: any gender but 1 (`GetGender` 0x006A3650) takes the other branch: no beard and no stubble, Hair Color
    /// (374707) and Eyebrow Color (374711), whatever the race or the beards list.
    #[test]
    fn build_slider_entries_any_gender_but_one_gets_no_beard_or_stubble() {
        let c = config();
        for gender in [0, 2] {
            for race in [1, 2, 3] {
                let s = built(&c, race, gender, 5, 0.0);
                assert!(
                    !s.iter().any(|s| s.id == 0x2A || s.id == 0x26),
                    "race {race} gender {gender}"
                );
                assert_eq!(entry(&s, 0x2B).name, "374707");
                assert_eq!(entry(&s, 0x27).name, "374711");
            }
        }
    }

    /// 0x0080C973 to 0x0080CD27: any gender but 1 gets the make-up: each colour 0 to its list's count less 1, whole numbers,
    /// each intensity 0 to 1, not whole numbers.
    #[test]
    fn build_slider_entries_any_gender_but_one_gets_the_make_up() {
        let c = config();
        for gender in [0, 2] {
            let s = built(&c, 3, gender, 5, 0.0);
            assert_eq!(spec(&s, 0x2E), ("374695".into(), 0.0, 24.0, true));
            assert_eq!(spec(&s, 0x2F), ("374696".into(), 0.0, 1.0, false));
            assert_eq!(spec(&s, 0x30), ("374697".into(), 0.0, 24.0, true));
            assert_eq!(spec(&s, 0x31), ("374698".into(), 0.0, 1.0, false));
            assert_eq!(spec(&s, 8), ("374699".into(), 0.0, 30.0, true));
            assert_eq!(spec(&s, 9), ("374700".into(), 0.0, 1.0, false));
        }
    }

    /// Outside the gender branch every hero gets the same sliders: 0 to 7, 0xA to 0x25, 0x28, 0x29, 0x2B, 0x27, 0x2C, 0x2D
    /// and 0x32 to 0x39, but never 0x37.
    #[test]
    fn build_slider_entries_every_hero_gets_the_common_set() {
        let c = config();
        let common: Vec<u8> = (0..=7)
            .chain(0xA..=0x25)
            .chain([0x27, 0x28, 0x29, 0x2B, 0x2C, 0x2D])
            .chain([0x32, 0x33, 0x34, 0x35, 0x36, 0x38, 0x39])
            .collect();
        for (race, gender, background) in HEROES {
            let s = built(&c, race, gender, background, 0.0);
            for id in &common {
                assert_eq!(s.iter().filter(|s| s.id == *id).count(), 1, "slider {id:#x}");
            }
            assert!(!s.iter().any(|s| s.id == 0x37));
        }
    }

    /// `AddAppearanceSlider` 0x00739B10: each defined id adds one slider at the list's end (0x00739CB1 / 0x00739CD8), so the
    /// sliders run in the caller's call order (0x00739D20), each in the group the call gives (0x00739C23).
    #[test]
    fn add_appearance_slider_appends_in_call_order_with_the_calls_group() {
        let s = built(&config(), 3, 1, 5, 0.0);
        let ids: Vec<u8> = s.iter().take(9).map(|s| s.id).collect();
        assert_eq!(ids, [0x28, 0x2C, 0x2D, 0x22, 0x23, 0x24, 0x29, 0x2A, 0x2B]);
        let group = |id: u8| s.iter().find(|s| s.id == id).unwrap().group;
        assert_eq!(group(0x28), 0);
        assert_eq!(group(0x2C), 1);
        assert_eq!(group(0x2A), 2);
        assert_eq!(group(0xA), 3);
        assert_eq!(group(0x1E), 4);
        assert_eq!(group(0), 5);
        assert_eq!(group(0xB), 6);
        assert_eq!(group(0x1F), 7);
        assert_eq!(group(0x39), 8);
        // The calls go group by group: the groups never step back along the list.
        assert!(s.windows(2).all(|w| w[0].group <= w[1].group));
    }

    /// `AddAppearanceSlider` 0x00739B10: the slider takes its definition's label (+4), integral flag (+0x40), minimum
    /// (+0x44) and maximum (+0x48), and its value from the definition's getter on the paperdoll (0x00739C15): the Preset
    /// slider's getter `GetHeadPreset` returns the value kept.
    #[test]
    fn add_appearance_slider_takes_the_definitions_label_range_flag_and_getters_value() {
        let s = built(&config(), 3, 1, 5, 2.0);
        let of = |id: u8| s.iter().find(|s| s.id == id).unwrap();
        let beard = of(0x2A);
        assert_eq!(beard.name, "374705");
        assert!(beard.integral);
        assert_eq!((beard.min, beard.max), (0.0, 6.0));
        let intensity = of(0x24);
        assert_eq!(intensity.name, "374703");
        assert!(!intensity.integral);
        assert_eq!((intensity.min, intensity.max), (0.4, 1.0));
        assert_eq!(of(0x28).value, 2.0);
    }

    /// `AddAppearanceSlider` 0x00739B10 keeps the Beard slider's (0x2A) place at +0x114 (0x00739CDD-0x00739CFA), -1 with
    /// none; `CharGenUpdateBeardMessage` 0x00737050 reads the beard there. With no beard slider there is no beard, and the
    /// Mouth and Jaw / Cheeks groups stay enabled.
    #[test]
    fn add_appearance_slider_keeps_the_beard_sliders_place() {
        let c = config();
        let human_male = built(&c, 3, 1, 5, 0.0);
        assert_eq!(human_male.iter().position(|s| s.id == 0x2A), Some(7));
        assert!(bearded(&human_male, &[(0x2A, 2.0)]));
        let elf_male = built(&c, 2, 1, 3, 0.0);
        assert!(!bearded(&elf_male, &[]));
        let view = AppearanceView {
            groups: (0..10).map(|i| i.to_string()).collect(),
            sliders: elf_male,
            beard: false,
        };
        for g in BEARD_GROUPS {
            assert_eq!(
                get(&view, &["AppearanceSliderGroups", &g.to_string(), "Enabled"]).as_deref(),
                Some("1")
            );
        }
    }

    /// `CharGenStartAppearanceScene` 0x00739D20 sets groups 5 and 6 (Mouth and Jaw / Cheeks) enabled as the page starts
    /// (slot +0x54 with 1 at 0x00739DAB and 0x00739DDF), before any beard is read; every other group is enabled too.
    #[test]
    fn char_gen_start_appearance_scene_enables_groups_five_and_six() {
        let groups = group_enabled(false);
        assert_eq!(BEARD_GROUPS, [5, 6]);
        for g in BEARD_GROUPS {
            assert_eq!(groups[g], "1");
        }
        assert!(groups.iter().all(|e| e == "1"));
    }

    fn beard_slider(value: f32) -> Slider {
        Slider {
            id: BEARD_SLIDER,
            name: "Beard".into(),
            group: 6,
            value,
            stored: value,
            min: 0.0,
            max: 5.0,
            integral: true,
        }
    }

    fn group_enabled(beard: bool) -> Vec<String> {
        let view = AppearanceView {
            groups: (0..10).map(|i| i.to_string()).collect(),
            sliders: vec![],
            beard,
        };
        (0..10)
            .map(|g| get(&view, &["AppearanceSliderGroups", &g.to_string(), "Enabled"]).unwrap())
            .collect()
    }

    /// 0x00737050: the Beard slider's value above 1e-6 (0x0073709C against 0x00B1AB70) is a beard, and groups 5 and 6 are
    /// set not enabled.
    #[test]
    fn handle_message_char_gen_update_beard_message_disables_the_groups_above_the_threshold() {
        assert!(bearded(&[beard_slider(1.0)], &[]));
        assert!(bearded(&[beard_slider(BEARD_THRESHOLD * 2.0)], &[]));
        let enabled = group_enabled(true);
        for g in BEARD_GROUPS {
            assert_eq!(enabled[g], "0");
        }
    }

    /// 0x00737050: a value at or below 1e-6 (TEST AH,0x41 at 0x007370A4 takes equal and less) is no beard, and groups 5 and
    /// 6 are set enabled.
    #[test]
    fn handle_message_char_gen_update_beard_message_enables_the_groups_at_or_below_the_threshold() {
        assert!(!bearded(&[beard_slider(BEARD_THRESHOLD)], &[]));
        assert!(!bearded(&[beard_slider(0.0)], &[]));
        assert!(!bearded(&[beard_slider(-1.0)], &[]));
        let enabled = group_enabled(false);
        for g in BEARD_GROUPS {
            assert_eq!(enabled[g], "1");
        }
    }

    /// 0x00737050 compares the slider's value itself, not a list entry: 0.3 (which would round to the empty first beard)
    /// and a value past any list's end are beards.
    #[test]
    fn handle_message_char_gen_update_beard_message_reads_the_value_not_the_list() {
        assert!(bearded(&[beard_slider(0.3)], &[]));
        assert!(bearded(&[beard_slider(100.0)], &[]));
    }

    /// 0x00737050 reads the slider's current value: one the movie moved wins over the one it was built with.
    #[test]
    fn handle_message_char_gen_update_beard_message_reads_the_moved_value() {
        assert!(bearded(&[beard_slider(0.0)], &[(BEARD_SLIDER, 2.0)]));
        assert!(!bearded(&[beard_slider(2.0)], &[(BEARD_SLIDER, 0.0)]));
        assert!(!bearded(&[beard_slider(0.0)], &[(0x29, 2.0)]));
    }

    /// 0x00737050 with +0x114 below 0 (JL at 0x0073705D): no Beard slider is no beard.
    #[test]
    fn handle_message_char_gen_update_beard_message_without_a_beard_slider_is_no_beard() {
        let mut other = beard_slider(3.0);
        other.id = 0x29;
        assert!(!bearded(&[other], &[]));
        assert!(!bearded(&[], &[]));
    }

    /// 0x00737050 switches only groups 5 and 6.
    #[test]
    fn handle_message_char_gen_update_beard_message_switches_only_groups_5_and_6() {
        assert_eq!(BEARD_GROUPS, [5, 6]);
        for beard in [false, true] {
            let enabled = group_enabled(beard);
            for (g, e) in enabled.iter().enumerate() {
                if !BEARD_GROUPS.contains(&g) {
                    assert_eq!(e, "1");
                }
            }
        }
    }

    /// `AddAppearanceSlider` 0x00739B10 takes the first definition with the id (the loop breaks there, 0x00739B87): each id
    /// is on the screen once.
    #[test]
    fn add_appearance_slider_adds_each_id_once() {
        let c = config();
        for (race, gender) in [(3, 1), (3, 2), (2, 1), (1, 1)] {
            let s = built(&c, race, gender, 5, 0.0);
            let mut ids: Vec<u8> = s.iter().map(|s| s.id).collect();
            ids.sort_unstable();
            ids.dedup();
            assert_eq!(ids.len(), s.len());
        }
    }

    /// `LoadHeadPreset` 0x0080AC50 through `preset`: the hero's race and gender's list, the value cut (1.7 the second), and
    /// the empty name of a value past the end or below -1 (0x0080AD21) is no file to load.
    #[test]
    fn load_head_preset_names_the_file_to_load() {
        let c = config();
        let lists = c.lists(race_gender(3, 1));
        assert_eq!(preset(&lists, 1.7).as_deref(), Some("e1"));
        assert_eq!(preset(&lists, 9.0), None);
        assert_eq!(preset(&lists, -1.0), None);
        assert_eq!(preset(&lists, -0.5).as_deref(), Some("e0"));
    }

    /// `SetHeadPreset` 0x0080AD80 loads through `LoadHeadPreset`, which reads the sliders back from the new preset
    /// (`ReadSlidersFromRecipe` 0x00805F20): each slider takes the new preset's value, whatever the old preset held.
    #[test]
    fn set_head_preset_reads_the_sliders_back_from_the_new_preset() {
        let c = config();
        let lists = c.lists(race_gender(3, 1));
        let label = |id: u32| id.to_string();
        let build = |models: &[(String, f32)], at: f32| sliders(&lists, 3, 1, 5, None, models, at, &label);
        let mouth = |s: &[Slider]| s.iter().find(|s| s.id == 0).cloned().unwrap();
        let old = build(&[("UH_MTH_14a_0".to_owned(), 0.9)], 0.0);
        let new = build(
            &[("UH_MTH_14a_0".to_owned(), 0.3), ("UH_MTH_05a_0".to_owned(), 0.1)],
            1.0,
        );
        let (old, new) = (mouth(&old), mouth(&new));
        assert!((new.stored - 0.2).abs() < 1e-6);
        assert!((new.value - shown(0, 0, 0.2)).abs() < 1e-6);
        assert!((old.stored - new.stored).abs() > 0.5);
        assert_eq!(build(&[], 1.0).iter().find(|s| s.id == 0x28).unwrap().stored, 1.0);
    }

    /// A dwarf (racial type 1) is 2, plus one for a gender not 1 (0x007FDCA0).
    #[test]
    fn a_dwarf_is_two_male_three_female() {
        assert_eq!(race_gender(1, 1), 2);
        assert_eq!(race_gender(1, 2), 3);
    }

    /// An elf (racial type 2) is 4, plus one for a gender not 1 (0x007FDCA0).
    #[test]
    fn an_elf_is_four_male_five_female() {
        assert_eq!(race_gender(2, 1), 4);
        assert_eq!(race_gender(2, 2), 5);
    }

    /// Any racial type but 1 and 2 is the human's 0, plus one for a gender not 1 (0x007FDCA0).
    #[test]
    fn any_other_race_is_the_humans_zero_or_one() {
        for race in [3, 0, -1, 4, 100] {
            assert_eq!(race_gender(race, 1), 0, "race {race}");
            assert_eq!(race_gender(race, 2), 1, "race {race}");
        }
    }

    /// Only gender 1 is male: 0, 2 and any other gender add the female's one (0x007FDCA0).
    #[test]
    fn only_gender_one_is_male() {
        for race in [1, 2, 3] {
            let male = race_gender(race, 1);
            for gender in [0, 2, 3, 255] {
                assert_eq!(race_gender(race, gender), male + 1, "race {race} gender {gender}");
            }
        }
    }

    /// `GetHeroRaceGenderIndex` (0x007FDCF0) is `GetRaceGenderIndex` (0x007FDCA0) of the paperdoll's hero (+0x58): the
    /// six heroes' indices, human 0 and 1, dwarf 2 and 3, elf 4 and 5, male before female.
    #[test]
    fn get_hero_race_gender_index_of_the_six_heroes() {
        for (race, gender, index) in [(3, 1, 0), (3, 2, 1), (1, 1, 2), (1, 2, 3), (2, 1, 4), (2, 2, 5)] {
            assert_eq!(race_gender(race, gender), index, "race {race} gender {gender}");
        }
    }

    /// `GetNoseShapeCount` (0x007FE610) looks its count up by the hero's index (0x007FDCF0), and `BuildSliderEntries`
    /// (0x0080ADA0) makes it the Nose slider's (0x1E) top: each hero's slider runs to its own race and gender's count.
    #[test]
    fn the_nose_slider_tops_at_the_heros_own_count() {
        let c = config();
        for (race, gender, background) in [(3, 1, 5), (3, 2, 5), (1, 1, 4), (1, 2, 4), (2, 1, 3), (2, 2, 3)] {
            let nose = built(&c, race, gender, background, 0.0)
                .into_iter()
                .find(|s| s.id == 0x1E)
                .expect("the Nose slider is built");
            let count = get_nose_shape_count(race_gender(race, gender)) as f32;
            assert_eq!(nose.max, count, "race {race} gender {gender}");
        }
        // The heroes' counts differ (a human female's 4, an elf male's 5), so the index picks the hero's own.
        assert_ne!(
            get_nose_shape_count(race_gender(3, 2)),
            get_nose_shape_count(race_gender(3, 1))
        );
        assert_ne!(
            get_nose_shape_count(race_gender(2, 1)),
            get_nose_shape_count(race_gender(2, 2))
        );
    }

    /// Each listed group of ids gives its pair of scales for race and gender `rg` (0x007FDD00).
    fn assert_scales(rg: u8, table: &[(&[u8], (f32, f32))]) {
        for (ids, pair) in table {
            for &id in *ids {
                assert_eq!(scales(rg, id), *pair, "rg {rg} id {id:#x}");
            }
        }
    }

    /// The ids up to 0x21 that no group of `table` lists.
    fn unlisted(table: &[(&[u8], (f32, f32))]) -> Vec<u8> {
        (0..=0x21u8)
            .filter(|id| !table.iter().any(|(ids, _)| ids.contains(id)))
            .collect()
    }

    const MAN: &[(&[u8], (f32, f32))] = &[
        (&[0, 0x12, 0x1C], (0.8, 0.8)),
        (&[2, 4, 0x14, 0x17, 0x1A], (0.8, 1.0)),
        (&[6], (0.5, 0.3)),
        (&[0xB, 0x1B], (0.4, 1.0)),
        (&[0xC], (0.5, 0.4)),
        (&[0xE], (1.0, 0.5)),
        (&[0xF, 0x21], (1.0, 0.4)),
        (&[0x11, 0x19], (1.0, 0.8)),
        (&[0x13, 0x16, 0x1F], (1.0, 0.6)),
        (&[0x15], (0.6, 0.4)),
        (&[0x18], (0.5, 0.6)),
        (&[0x1D], (0.6, 0.6)),
        (&[0x20], (0.2, 1.0)),
    ];
    const WOMAN: &[(&[u8], (f32, f32))] = &[
        (&[0, 2, 0x13, 0x15, 0x16, 0x19], (0.6, 0.6)),
        (&[4, 0x1F], (0.6, 1.0)),
        (&[6], (0.5, 0.3)),
        (&[0xC], (0.5, 0.4)),
        (&[0xD], (1.0, 0.7)),
        (&[0xE], (1.0, 0.5)),
        (&[0x10], (0.8, 0.8)),
        (&[0x11, 0x12], (0.8, 0.6)),
        (&[0x14, 0x1C], (0.6, 0.8)),
        (&[0x17, 0x1A], (0.2, 0.8)),
        (&[0x18], (0.5, 0.6)),
        (&[0x1B], (0.3, 0.8)),
        (&[0x1D], (0.3, 1.0)),
        (&[0x20], (0.2, 1.0)),
        (&[0x21], (0.6, 0.4)),
    ];
    const DWARF: &[(&[u8], (f32, f32))] = &[
        (&[0], (0.8, 0.6)),
        (&[6], (0.3, 0.3)),
        (&[0xC, 0x21], (1.0, 0.4)),
        (&[0xE], (0.1, 0.5)),
        (&[0x15], (1.0, 0.5)),
        (&[0x18], (0.6, 0.8)),
    ];
    const DWARF_WOMAN: &[(&[u8], (f32, f32))] = &[
        (&[0, 0x15], (0.8, 0.6)),
        (&[2], (0.8, 1.0)),
        (&[6], (0.6, 0.3)),
        (&[0xC, 0xE], (1.0, 0.5)),
        (&[0x11], (1.0, 0.6)),
        (&[0x12], (0.6, 0.8)),
        (&[0x16, 0x19, 0x1C, 0x21], (0.6, 1.0)),
        (&[0x17], (0.3, 0.6)),
        (&[0x18], (0.5, 0.6)),
        (&[0x1A, 0x1B, 0x1D], (0.3, 1.0)),
    ];
    const ELF: &[(&[u8], (f32, f32))] = &[
        (&[0, 4, 0x12], (0.8, 0.8)),
        (&[2], (0.7, 0.6)),
        (&[6], (0.5, 0.3)),
        (&[0xB, 0x20], (0.4, 1.0)),
        (&[0xC], (0.5, 0.4)),
        (&[0xE], (1.0, 0.5)),
        (&[0x10], (1.0, 0.8)),
        (&[0x11, 0x13, 0x1F], (1.0, 0.6)),
        (&[0x14, 0x16], (0.6, 1.0)),
        (&[0x15], (0.6, 0.8)),
        (&[0x18], (0.5, 0.6)),
        (&[0x19, 0x1C], (0.6, 0.6)),
        (&[0x1A, 0x1B], (0.5, 0.8)),
        (&[0x1D], (0.4, 0.6)),
        (&[0x21], (0.8, 0.2)),
    ];
    const ELF_WOMAN: &[(&[u8], (f32, f32))] = &[
        (&[0, 4, 0x12, 0x15], (0.6, 0.6)),
        (&[2], (0.5, 1.0)),
        (&[6], (0.5, 0.3)),
        (&[0xB, 0x20], (0.4, 1.0)),
        (&[0xC, 0x18], (0.5, 0.4)),
        (&[0xE], (1.0, 0.5)),
        (&[0x10], (0.6, 1.0)),
        (&[0x11], (1.0, 0.6)),
        (&[0x13], (0.8, 0.5)),
        (&[0x14], (0.6, 0.8)),
        (&[0x16], (0.6, 0.3)),
        (&[0x17], (0.2, 0.5)),
        (&[0x19], (0.6, 0.4)),
        (&[0x1A], (0.2, 1.0)),
        (&[0x1B], (0.3, 0.6)),
        (&[0x1C], (0.4, 0.8)),
        (&[0x1D], (0.3, 0.5)),
        (&[0x21], (0.4, 0.3)),
    ];

    /// 0x007FDD00 stores 1 into both scales first (0x007FDD07, 0x007FDD0E): an id a table does not list, an id past 0x21
    /// (the `JA` at each switch) and an index past 5 (0x007FDD18) leave 1 and 1. The elf man falls to the elf woman's
    /// switch, so his own unlisted ids are tested in `get_morph_slider_scales_elf_man`.
    #[test]
    fn get_morph_slider_scales_default_one_and_one() {
        for (rg, table) in [(0, MAN), (1, WOMAN), (2, DWARF), (3, DWARF_WOMAN), (5, ELF_WOMAN)] {
            for id in unlisted(table) {
                assert_eq!(scales(rg, id), (1.0, 1.0), "rg {rg} id {id:#x}");
            }
        }
        for rg in 0..6u8 {
            for id in [0x22u8, 0x28, 0x39, 0xFF] {
                assert_eq!(scales(rg, id), (1.0, 1.0), "rg {rg} id {id:#x}");
            }
        }
        for rg in [6u8, 7, 0xFF] {
            for id in 0..=0x21u8 {
                assert_eq!(scales(rg, id), (1.0, 1.0), "rg {rg} id {id:#x}");
            }
        }
    }

    /// The human man's switch (index 0, 0x007FDD00).
    #[test]
    fn get_morph_slider_scales_human_man() {
        assert_scales(0, MAN);
    }

    /// The human woman's switch (index 1, 0x007FDD00).
    #[test]
    fn get_morph_slider_scales_human_woman() {
        assert_scales(1, WOMAN);
    }

    /// The dwarf man's switch (index 2, 0x007FDD00): six groups, the rest 1 and 1.
    #[test]
    fn get_morph_slider_scales_dwarf_man() {
        assert_scales(2, DWARF);
        assert_eq!(scales(2, 2), (1.0, 1.0));
        assert_eq!(scales(2, 0x1D), (1.0, 1.0));
    }

    /// The dwarf woman's switch (index 3, 0x007FDD00).
    #[test]
    fn get_morph_slider_scales_dwarf_woman() {
        assert_scales(3, DWARF_WOMAN);
    }

    /// The elf man's switch (index 4, 0x007FDD00); an id up to 0x21 it does not list falls to the elf woman's switch,
    /// and one neither lists keeps 1 and 1.
    #[test]
    fn get_morph_slider_scales_elf_man() {
        assert_scales(4, ELF);
        for id in unlisted(ELF) {
            assert_eq!(scales(4, id), scales(5, id), "id {id:#x}");
        }
        assert_eq!(scales(4, 0x17), (0.2, 0.5));
        assert_eq!(scales(4, 0x1E), (1.0, 1.0));
    }

    /// The elf woman's switch (index 5, 0x007FDD00).
    #[test]
    fn get_morph_slider_scales_elf_woman() {
        assert_scales(5, ELF_WOMAN);
    }

    /// `SliderWeightFromValue` (0x007FEBB0) scales a signed slider's negative half by lo and its positive half by hi, the
    /// hero's own race and gender's (0x007FDD00): the ends of the human man's 6 are -0.5 and 0.3, the dwarf man's -0.3 and
    /// 0.3; the elf man's 0x17 takes the elf woman's 0.5 top; `SliderValueFromWeight` (0x007FE9E0) shows them as -1 and 1.
    #[test]
    fn get_morph_slider_scales_ends_of_the_weights() {
        for (rg, id, lo, hi) in [
            (0u8, 6u8, 0.5f32, 0.3f32),
            (2, 6, 0.3, 0.3),
            (4, 0x17, 0.2, 0.5),
            (1, 0x21, 0.6, 0.4),
        ] {
            assert!((weight(rg, id, -1.0) + lo).abs() < 1e-6, "rg {rg} id {id:#x}");
            assert!((weight(rg, id, 1.0) - hi).abs() < 1e-6, "rg {rg} id {id:#x}");
            assert!((shown(rg, id, -lo) + 1.0).abs() < 1e-5, "rg {rg} id {id:#x}");
            assert!((shown(rg, id, hi) - 1.0).abs() < 1e-5, "rg {rg} id {id:#x}");
        }
    }

    /// A morph slider's value made a weight and shown again is the value (0x007FEBB0 and 0x007FE9E0), for the signed, the
    /// inverted and the unsigned ones; a preset's pair reads back as its positive target less its negative.
    #[test]
    fn weights_and_values() {
        for rg in 0..6u8 {
            for id in [0u8, 6, 0xD, 0xF, 0x17, 0x20, 0x21] {
                for v in [-1.0f32, -0.4, 0.0, 0.3, 1.0] {
                    // Cheek Shallow / Full and Cheek Width run 0 to 1 in the movie.
                    if matches!(id, 0xD | 0xF) && v < 0.0 {
                        continue;
                    }
                    let back = shown(rg, id, weight(rg, id, v));
                    assert!((back - v).abs() < 1e-4, "rg {rg} id {id:#x}: {v} came back {back}");
                }
            }
        }
        // The human man's Mouth Height scales 0.8 either way.
        assert!((weight(0, 0, -0.5) + 0.4).abs() < 1e-6);
        let models = vec![
            ("UH_MTH_14a_0".to_owned(), 0.3),
            ("UH_MTH_05a_0".to_owned(), 0.1),
            ("UHM_CHM_10a_0".to_owned(), 1.0),
        ];
        let read = read_back(0, &models);
        let of = |id: u8| read.iter().find(|(i, _)| *i == id).map(|(_, w)| *w);
        assert!((of(0).unwrap() - 0.2).abs() < 1e-6);
        assert_eq!(of(0xA), Some(2.0));
        assert_eq!(of(0x1E), Some(0.0));
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-6
    }

    /// `SliderValueFromWeight` (0x007FE9E0), signed, below -0.001: the weight over lo, floored at -1 (0x007FEA31). The human
    /// man's 6 has lo 0.5.
    #[test]
    fn slider_value_from_weight_signed_negative_half() {
        assert!(near(shown(0, 6, -0.25), -0.5));
        assert!(near(shown(0, 6, -0.5), -1.0));
        assert_eq!(shown(0, 6, -2.0), -1.0);
        assert!(near(shown(0, 6, -0.0015), -0.003));
    }

    /// `SliderValueFromWeight` (0x007FE9E0), signed, above 0.001: the weight over hi, capped at 1 (0x007FEA87). The human
    /// man's 6 has hi 0.3.
    #[test]
    fn slider_value_from_weight_signed_positive_half() {
        assert!(near(shown(0, 6, 0.15), 0.5));
        assert!(near(shown(0, 6, 0.3), 1.0));
        assert_eq!(shown(0, 6, 0.9), 1.0);
        assert!(near(shown(0, 6, 0.0015), 0.005));
    }

    /// `SliderValueFromWeight` (0x007FE9E0), signed, from -0.001 to 0.001 both ends taken (0x007FEA12, 0x007FEA69): 0, or 1
    /// for the inverted Cheek Shallow / Full (0xD).
    #[test]
    fn slider_value_from_weight_signed_dead_zone() {
        for w in [-0.001f32, -0.0005, 0.0, 0.0005, 0.001] {
            assert_eq!(shown(0, 6, w), 0.0, "w {w}");
            assert_eq!(shown(1, 0xD, w), 1.0, "w {w}");
        }
    }

    /// `SliderValueFromWeight` (0x007FE9E0), signed and inverted (0xD; the human woman's scales 1.0 and 0.7): the weight is
    /// taken from its half's scale first (0x007FEA21, 0x007FEA77), so lo or hi shows as 0; the negative half is only floored
    /// at -1 and the positive only capped at 1, so they run past 1 and below -1.
    #[test]
    fn slider_value_from_weight_signed_inverted() {
        assert!(near(shown(1, 0xD, 0.7), 0.0));
        assert!(near(shown(1, 0xD, 0.35), 0.5));
        assert!(near(shown(1, 0xD, 2.0), (0.7 - 2.0) / 0.7));
        assert!(near(shown(1, 0xD, -0.5), 1.5));
        assert!(near(shown(1, 0xD, -1.0), 2.0));
    }

    /// `SliderValueFromWeight` (0x007FE9E0), unsigned (Ear Size, 0x20; the human man's scales 0.2 and 1.0):
    /// 2 * (weight + lo) / (lo + hi) - 1 clamped to -1..1 (0x007FEB12 to 0x007FEB94).
    #[test]
    fn slider_value_from_weight_unsigned() {
        assert!(near(shown(0, 0x20, -0.2), -1.0));
        assert!(near(shown(0, 0x20, 0.4), 0.0));
        assert!(near(shown(0, 0x20, 1.0), 1.0));
        assert!(near(shown(0, 0x20, 0.1), -0.5));
        assert_eq!(shown(0, 0x20, -0.5), -1.0);
        assert_eq!(shown(0, 0x20, 2.0), 1.0);
    }

    /// `SliderValueFromWeight` (0x007FE9E0) takes the hero's race and gender's scales (`GetMorphSliderScales` 0x007FDD00 at
    /// 0x007FE9EF): the same weight shows differently for the human man (6: lo 0.5; 0x20: 0.2 and 1.0) and the dwarf woman
    /// (6: lo 0.6) or the elf man (0x20: 0.4 and 1.0).
    #[test]
    fn slider_value_from_weight_takes_the_race_and_genders_scales() {
        assert!(near(shown(0, 6, -0.3), -0.6));
        assert!(near(shown(3, 6, -0.3), -0.5));
        assert!(near(shown(0, 0x20, -0.2), -1.0));
        assert!(near(shown(4, 0x20, -0.2), 2.0 * 0.2 / 1.4 - 1.0));
    }

    /// `SliderWeightFromValue` (0x007FEBB0), signed, a value below 0: lo times the value (0x007FEBDC). The human man's 6 has
    /// lo 0.5.
    #[test]
    fn slider_weight_from_value_signed_negative_half() {
        assert!(near(weight(0, 6, -0.5), -0.25));
        assert!(near(weight(0, 6, -1.0), -0.5));
    }

    /// `SliderWeightFromValue` (0x007FEBB0), signed, a value of 0 or above: hi times the value (0x007FEBF0; 0 itself takes hi,
    /// the compare at 0x007FEBD7). The human man's 6 has hi 0.3.
    #[test]
    fn slider_weight_from_value_signed_positive_half() {
        assert!(near(weight(0, 6, 0.5), 0.15));
        assert!(near(weight(0, 6, 1.0), 0.3));
        assert_eq!(weight(0, 6, 0.0), 0.0);
    }

    /// `SliderWeightFromValue` (0x007FEBB0), signed and inverted (0xD; the human woman's scales 1.0 and 0.7): the scale of
    /// the value's half less it times the value (0x007FEC0A), so 0 gives hi and 1 gives 0.
    #[test]
    fn slider_weight_from_value_signed_inverted() {
        assert!(near(weight(1, 0xD, 0.0), 0.7));
        assert!(near(weight(1, 0xD, 1.0), 0.0));
        assert!(near(weight(1, 0xD, 0.5), 0.35));
        assert!(near(weight(1, 0xD, -0.5), 1.5));
    }

    /// `SliderWeightFromValue` (0x007FEBB0), unsigned (Ear Size, 0x20; the human man's scales 0.2 and 1.0):
    /// (value + 1) * 0.5 * (lo + hi) - lo (0x007FEC3E to 0x007FEC57).
    #[test]
    fn slider_weight_from_value_unsigned() {
        assert!(near(weight(0, 0x20, -1.0), -0.2));
        assert!(near(weight(0, 0x20, 1.0), 1.0));
        assert!(near(weight(0, 0x20, 0.0), 0.4));
        assert!(near(weight(0, 0x20, 0.5), 0.7));
    }

    /// `SliderWeightFromValue` (0x007FEBB0) takes the hero's race and gender's scales (`GetMorphSliderScales` 0x007FDD00 at
    /// 0x007FEBBF): the human man's 6 (lo 0.5) against the dwarf woman's (lo 0.6), the human man's 0x20 (0.2, 1.0) against
    /// the elf man's (0.4, 1.0).
    #[test]
    fn slider_weight_from_value_takes_the_race_and_genders_scales() {
        assert!(near(weight(0, 6, -1.0), -0.5));
        assert!(near(weight(3, 6, -1.0), -0.6));
        assert!(near(weight(0, 0x20, 0.0), 0.4));
        assert!(near(weight(4, 0x20, 0.0), 0.3));
    }
    /// `GetNoseShapeCount` (0x007FE610): 6, 4, 6, 6, 5, 6 shapes for the race and gender indexes 0 to 5 (the jump table at
    /// 0x007FE61A), none for an index past 5 (0x007FE633).
    #[test]
    fn get_nose_shape_count_by_race_and_gender() {
        let counts: Vec<usize> = (0..=7).map(get_nose_shape_count).collect();
        assert_eq!(counts, [6, 4, 6, 6, 5, 6, 0, 0]);
        assert_eq!(get_nose_shape_count(0xFF), 0);
    }

    /// `BuildSliderEntries` (0x0080ADA0, at 0x0080B6BF) makes the count the Nose slider's (0x1E) top, from 0: a human man's
    /// runs to 6, a human woman's to 4, a dwarf's to 6, an elf man's to 5, an elf woman's to 6.
    #[test]
    fn get_nose_shape_count_tops_the_nose_slider() {
        let c = config();
        for (race, gender, background, top) in [
            (3, 1, 5, 6.0),
            (3, 2, 5, 4.0),
            (1, 1, 4, 6.0),
            (1, 2, 4, 6.0),
            (2, 1, 3, 5.0),
            (2, 2, 3, 6.0),
        ] {
            let nose = built(&c, race, gender, background, 0.0)
                .into_iter()
                .find(|s| s.id == 0x1E)
                .expect("the Nose slider is built");
            assert_eq!((nose.min, nose.max), (0.0, top), "race {race} gender {gender}");
            assert!(nose.integral);
        }
    }

    /// `ReadSlidersFromRecipe` (0x00805F20) and `ApplySliderValues` (0x00808510) walk as many of a race and gender's nose
    /// shapes (0x007FE650) as 0x007FE610 counts: each list holds that many, and the last of them reads back as the count.
    #[test]
    fn get_nose_shape_count_bounds_the_nose_shapes() {
        for (index, shapes) in NOSE_SHAPES.iter().enumerate() {
            let rg = index as u8;
            assert_eq!(shapes.len(), get_nose_shape_count(rg), "rg {rg}");
            let (last, _) = shapes[shapes.len() - 1];
            let read = read_back(rg, &[(last.to_owned(), 1.0)]);
            let nose = read.iter().find(|(id, _)| *id == 0x1E).map(|(_, v)| *v);
            assert_eq!(nose, Some(get_nose_shape_count(rg) as f32), "rg {rg}");
        }
    }

    /// `GetNoseShapeTarget` (0x007FE650): the human man's (index 0) shapes 0 to 5.
    #[test]
    fn get_nose_shape_target_human_man() {
        assert_eq!(
            NOSE_SHAPES[0],
            [
                ("UH_CHM_04a_0", 0.8),
                ("UH_CHM_02a_0", 0.8),
                ("UH_CHM_01a_0", 0.8),
                ("UH_CHM_03a_0", 0.8),
                ("UH_CHM_05a_0", 1.0),
                ("UH_CHM_06a_0", 1.0),
            ]
        );
    }

    /// `GetNoseShapeTarget` (0x007FE650): the human woman's (index 1) shapes 0 to 3.
    #[test]
    fn get_nose_shape_target_human_woman() {
        assert_eq!(
            NOSE_SHAPES[1],
            [
                ("UH_CHF_02a_0", 0.9),
                ("UH_CHF_04a_0", 0.7),
                ("UH_CHF_01a_0", 0.8),
                ("UH_CHF_03a_0", 0.7),
            ]
        );
    }

    /// `GetNoseShapeTarget` (0x007FE650): the dwarf man's (index 2) shapes 0 to 5.
    #[test]
    fn get_nose_shape_target_dwarf_man() {
        assert_eq!(
            NOSE_SHAPES[2],
            [
                ("UH_CDM_04a_0", 0.6),
                ("UH_CDM_03a_0", 0.8),
                ("UH_CDM_08a_0", 0.6),
                ("UH_CDM_09a_0", 0.7),
                ("UH_CDM_01a_0", 1.0),
                ("UH_CDM_02a_0", 0.7),
            ]
        );
    }

    /// `GetNoseShapeTarget` (0x007FE650): the dwarf woman's (index 3) shapes 0 to 5, UH_CDF_01a_0 named twice with two
    /// weights.
    #[test]
    fn get_nose_shape_target_dwarf_woman() {
        assert_eq!(
            NOSE_SHAPES[3],
            [
                ("UH_CDF_06a_0", 0.1),
                ("UH_CDF_03a_0", 0.6),
                ("UH_CDF_05a_0", 0.5),
                ("UH_CDF_01a_0", 0.7),
                ("UH_CDF_01a_0", 0.5),
                ("UH_CDF_04a_0", 0.6),
            ]
        );
    }

    /// `GetNoseShapeTarget` (0x007FE650): the elf man's (index 4) shapes 0 to 4.
    #[test]
    fn get_nose_shape_target_elf_man() {
        assert_eq!(
            NOSE_SHAPES[4],
            [
                ("UH_CEM_04a_0", 0.7),
                ("UH_CEM_03a_0", 0.8),
                ("UH_CEM_05a_0", 0.8),
                ("UH_CEM_02a_0", 0.8),
                ("UH_CEM_01a_0", 0.6),
            ]
        );
    }

    /// `GetNoseShapeTarget` (0x007FE650): the elf woman's (index 5) shapes 0 to 5.
    #[test]
    fn get_nose_shape_target_elf_woman() {
        assert_eq!(
            NOSE_SHAPES[5],
            [
                ("UH_CEF_03a_0", 0.6),
                ("UH_CEF_02a_0", 0.7),
                ("UH_CEF_06a_0", 0.7),
                ("UH_CEF_01a_0", 0.8),
                ("UH_CEF_04a_0", 0.8),
                ("UH_CEF_05a_0", 0.8),
            ]
        );
    }

    /// `GetNoseShapeTarget` (0x007FE650) picks its list by the hero's race and gender index (`GetHeroRaceGenderIndex`
    /// 0x007FDCF0, at 0x007FE8B3 and 0x007FE8D8): shape 0 is a different target for each race and gender.
    #[test]
    fn get_nose_shape_target_by_hero_race_and_gender() {
        let first = |race: i32, gender: i32| NOSE_SHAPES[usize::from(race_gender(race, gender))][0];
        assert_eq!(first(3, 1), ("UH_CHM_04a_0", 0.8));
        assert_eq!(first(3, 2), ("UH_CHF_02a_0", 0.9));
        assert_eq!(first(1, 1), ("UH_CDM_04a_0", 0.6));
        assert_eq!(first(1, 2), ("UH_CDF_06a_0", 0.1));
        assert_eq!(first(2, 1), ("UH_CEM_04a_0", 0.7));
        assert_eq!(first(2, 2), ("UH_CEF_03a_0", 0.6));
    }

    /// `ReadSlidersFromRecipe` (0x00805F20) reads the nose back as the first of 0x007FE650's shapes whose target weighs, so
    /// the dwarf woman's fifth shape, which names the fourth's target again, reads back as the fourth (4).
    #[test]
    fn get_nose_shape_target_dwarf_woman_twice_named_reads_back_first() {
        let (name, w) = NOSE_SHAPES[3][4];
        let read = read_back(3, &[(name.to_owned(), w)]);
        let nose = read.iter().find(|(id, _)| *id == 0x1E).map(|(_, v)| *v);
        assert_eq!(nose, Some(4.0));
    }

    /// `GetEyeShapeTargets` (0x007FE330) takes entry shape + index * 4 of its 24: four codes a race and gender, the face's
    /// target `UHM_<code>_0` and the lashes' `ULM_<code>_0`.
    #[test]
    fn get_eye_shape_targets_names() {
        let codes = [
            ["CHM_09a", "CHM_10a", "CHM_11a", "CHM_12a"],
            ["CHF_07a", "CHF_08a", "CHF_09a", "CHF_10a"],
            ["CDM_02a", "CDM_03a", "CDM_04a", "CDM_05a"],
            ["CDF_02a", "CDF_03a", "CDF_04a", "CDF_05a"],
            ["CEM_03a", "CEM_04a", "CEM_05a", "CEM_06a"],
            ["CEF_02a", "CEF_03a", "CEF_04a", "CEF_05a"],
        ];
        for (rg, row) in codes.iter().enumerate() {
            for (shape, code) in row.iter().enumerate() {
                let (face, lashes, _) = EYE_SHAPES[rg][shape];
                assert_eq!(face, format!("UHM_{code}_0"), "rg {rg} shape {shape}");
                assert_eq!(lashes, format!("ULM_{code}_0"), "rg {rg} shape {shape}");
            }
        }
    }

    /// The weights 0x007FE330 stores at 0x007FE339 to 0x007FE4D9 (1, and the floats 0.8 at 0x00AF7610, 0.7 at 0x00B03BF0,
    /// 0.6 at 0x00AF7618), four a race and gender.
    #[test]
    fn get_eye_shape_targets_weights() {
        let weights = [
            [1.0, 1.0, 1.0, 0.8],
            [0.7, 1.0, 0.7, 0.8],
            [0.6, 0.8, 0.8, 0.6],
            [0.6, 0.7, 0.6, 0.7],
            [0.7, 0.7, 0.8, 0.7],
            [0.7, 0.8, 0.8, 0.6],
        ];
        for (rg, row) in weights.iter().enumerate() {
            for (shape, w) in row.iter().enumerate() {
                assert_eq!(EYE_SHAPES[rg][shape].2, *w, "rg {rg} shape {shape}");
            }
        }
    }

    /// The face's and the lashes' targets 0x007FE330 gives are one shape's (the same code, entries 2n and 2n + 1 of its
    /// names), and the one weight goes to both.
    #[test]
    fn get_eye_shape_targets_face_and_lashes_pair() {
        for (rg, row) in EYE_SHAPES.iter().enumerate() {
            for (shape, (face, lashes, _)) in row.iter().enumerate() {
                assert_eq!(
                    face.strip_prefix("UHM_"),
                    lashes.strip_prefix("ULM_"),
                    "rg {rg} shape {shape}"
                );
            }
        }
    }

    /// `ReadSlidersFromRecipe` (0x00805F20) reads the Eye Shape slider (0xA) back as the first of the hero's own four face
    /// targets weighing more than 0.001, counted from 1, 0 for none; the lashes and another race and gender's targets count
    /// for nothing.
    #[test]
    fn get_eye_shape_targets_read_back() {
        let eye = |rg: u8, models: &[(&str, f32)]| {
            let models: Vec<(String, f32)> = models.iter().map(|(n, w)| ((*n).to_owned(), *w)).collect();
            read_back(rg, &models)
                .into_iter()
                .find(|(id, _)| *id == 0xA)
                .map(|(_, v)| v)
        };
        assert_eq!(eye(0, &[]), Some(0.0));
        assert_eq!(eye(0, &[("UHM_CHM_11a_0", 0.5)]), Some(3.0));
        assert_eq!(eye(0, &[("UHM_CHM_12a_0", 0.5), ("UHM_CHM_10a_0", 0.5)]), Some(2.0));
        assert_eq!(eye(0, &[("UHM_CHM_09a_0", 0.001), ("UHM_CHM_12a_0", 0.002)]), Some(4.0));
        assert_eq!(eye(0, &[("ULM_CHM_10a_0", 1.0)]), Some(0.0));
        assert_eq!(eye(0, &[("UHM_CEF_02a_0", 1.0)]), Some(0.0));
        assert_eq!(eye(5, &[("UHM_CEF_02a_0", 1.0)]), Some(1.0));
        assert_eq!(eye(3, &[("UHM_CDF_05a_0", 0.7)]), Some(4.0));
    }

    /// The tattoo list is the hero's own (0x00804390): a human 9 entries, a Dalish elf 17, a city elf 9, a Circle dwarf only
    /// the config's.
    #[test]
    fn the_tattoo_list_follows_race_and_background() {
        let config: Vec<String> = ["a", "b"].iter().map(|s| (*s).to_owned()).collect();
        assert_eq!(tattoo_list(3, 5, &config).len(), 9);
        assert_eq!(tattoo_list(2, 1, &config).len(), 17);
        let dalish = tattoo_list(2, 1, &config);
        assert_eq!(
            dalish[1],
            TattooEntry {
                mask: "UH_TAT_ED1_0T".into(),
                component: 2
            }
        );
        assert_eq!(dalish[2].component, 3);
        assert_eq!(tattoo_list(2, 3, &config).len(), 9);
        assert_eq!(tattoo_list(2, 6, &config).len(), 25);
        // A dwarf commoner: the mark of the casteless and the commoner's, 1 + 1 + 4.
        let commoner = tattoo_list(1, 2, &config);
        assert_eq!(commoner.len(), 6);
        assert_eq!(
            commoner[1],
            TattooEntry {
                mask: "UH_PMT_001_0T".into(),
                component: 3
            }
        );
        // A dwarf noble: the noble's four.
        assert_eq!(tattoo_list(1, 5, &config).len(), 5);
        // A race or background with nothing of its own takes the config's, four components each.
        assert_eq!(tattoo_list(1, 4, &config).len(), 1 + 8);
        assert_eq!(tattoo_list(0, 0, &[]).len(), 1);
    }

    /// A Dalish elf and a dwarf commoner wear their mark as the preset loads (0x00809F50); no one else does.
    #[test]
    fn default_tattoo_is_the_dalish_elf_and_the_dwarf_commoner() {
        assert!(default_tattoo(2, 1) && default_tattoo(1, 2));
        assert!(!default_tattoo(2, 2) && !default_tattoo(3, 1));
    }

    /// 0x0080AA9A to 0x0080AAE6: the tattoo is given only for background 1 with racial type 2, or background 2 with racial
    /// type 1; every other race and background, the human's included, goes on to 0x0080AB03 with none.
    #[test]
    fn load_head_preset_file_race_rule_takes_only_the_two_pairings() {
        for race in [0, RACIAL_DWARF, RACIAL_ELF, RACIAL_HUMAN, 4, -1] {
            for background in -1..=8 {
                let want = (race == RACIAL_ELF && background == 1) || (race == RACIAL_DWARF && background == 2);
                assert_eq!(
                    default_tattoo(race, background),
                    want,
                    "race {race} background {background}"
                );
            }
        }
    }

    /// The race rule's `SetTattoo(1.0)` (0x0080AAF7) comes after the list is rebuilt for the hero (`BuildTattooList`
    /// 0x0080AA8F), so it wears entry 1 of the hero's own list: the Dalish elf's ED1 at component 2, the dwarf commoner's
    /// PMT_001 at component 3, whatever the config's tattoos.
    #[test]
    fn load_head_preset_file_race_rule_wears_entry_one_of_the_rebuilt_list() {
        for (race, background, mask, component) in [
            (RACIAL_ELF, 1, "UH_TAT_ED1_0T", 2),
            (RACIAL_DWARF, 2, "UH_PMT_001_0T", 3),
        ] {
            assert!(default_tattoo(race, background));
            let list = tattoo_list(race, background, &config_ab());
            assert_eq!(pairs(&list[1..2]), [(mask, component)]);
            assert_eq!(set_tattoo_intensity(1.0, &list), Some(component));
        }
    }

    /// A list's (mask, component) pairs.
    fn pairs(list: &[TattooEntry]) -> Vec<(&str, i32)> {
        list.iter().map(|e| (e.mask.as_str(), e.component)).collect()
    }

    /// `mask` with components 0 to 3.
    fn four(mask: &str) -> Vec<(&str, i32)> {
        (0..4).map(|c| (mask, c)).collect()
    }

    /// The elf's marks: ED1 2, 3, 0, 1, then ED2 to ED4 0 to 3 (0x00804601).
    fn elf_marks() -> Vec<(&'static str, i32)> {
        let mut v: Vec<(&str, i32)> = [2, 3, 0, 1].iter().map(|&c| ("UH_TAT_ED1_0T", c)).collect();
        for m in ["UH_TAT_ED2_0T", "UH_TAT_ED3_0T", "UH_TAT_ED4_0T"] {
            v.extend(four(m));
        }
        v
    }

    /// The human's marks: H01 then H02, 0 to 3 (0x00804445).
    fn human_marks() -> Vec<(&'static str, i32)> {
        [four("UH_PCT_H01_0T"), four("UH_PCT_H02_0T")].concat()
    }

    fn config_ab() -> Vec<String> {
        vec!["a".to_owned(), "b".to_owned()]
    }

    /// 0x00804390 rebuilds the list from none (0x008043C2, 0x008043E4): whatever the hero, entry 0 is the empty mask,
    /// component 0, and only one such leads.
    #[test]
    fn build_tattoo_list_starts_with_none() {
        for (race, background) in [(3, 5), (2, 1), (2, 6), (1, 2), (1, 4), (0, 0)] {
            let list = tattoo_list(race, background, &config_ab());
            assert_eq!(pairs(&list[..1]), [("", 0)], "race {race} background {background}");
            assert_ne!(pairs(&list[1..2]), [("", 0)], "race {race} background {background}");
        }
    }

    /// 0x00804445: a human takes H01 then H02, each 0 to 3, and nothing else, whatever the background.
    #[test]
    fn build_tattoo_list_gives_a_human_the_two_human_marks() {
        let want = [vec![("", 0)], human_marks()].concat();
        for background in [1, 2, 5, 6] {
            assert_eq!(
                pairs(&tattoo_list(3, background, &config_ab())),
                want,
                "background {background}"
            );
        }
    }

    /// 0x0080443A: a Dalish elf (background 1) takes the elf's marks alone, ED1 in the order 2, 3, 0, 1.
    #[test]
    fn build_tattoo_list_gives_a_dalish_elf_the_elf_marks_alone() {
        let want = [vec![("", 0)], elf_marks()].concat();
        assert_eq!(pairs(&tattoo_list(2, 1, &config_ab())), want);
    }

    /// 0x008045E5: an elf of background 6 takes the human's marks, then the elf's.
    #[test]
    fn build_tattoo_list_gives_an_elf_of_background_six_both() {
        let want = [vec![("", 0)], human_marks(), elf_marks()].concat();
        assert_eq!(pairs(&tattoo_list(2, 6, &config_ab())), want);
    }

    /// 0x008045F8: an elf of any background but 1 and 6 takes the human's marks only.
    #[test]
    fn build_tattoo_list_gives_another_elf_the_human_marks() {
        let want = [vec![("", 0)], human_marks()].concat();
        for background in [0, 2, 3, 4, 5, 7] {
            assert_eq!(
                pairs(&tattoo_list(2, background, &config_ab())),
                want,
                "background {background}"
            );
        }
    }

    /// 0x0080494E: a dwarf of background 5 (noble) takes DN1, 0 to 3.
    #[test]
    fn build_tattoo_list_gives_a_dwarf_noble_dn1() {
        let want = [vec![("", 0)], four("UH_PCT_DN1_0T")].concat();
        assert_eq!(pairs(&tattoo_list(1, 5, &config_ab())), want);
    }

    /// 0x00804A34: a dwarf of background 2 takes PMT_001 at component 3 alone, then DC1 0 to 3; of background 6, DN1 first.
    #[test]
    fn build_tattoo_list_gives_a_dwarf_commoner_pmt_then_dc1() {
        let commoner = [vec![("", 0), ("UH_PMT_001_0T", 3)], four("UH_PCT_DC1_0T")].concat();
        assert_eq!(pairs(&tattoo_list(1, 2, &config_ab())), commoner);
        let six = [
            vec![("", 0)],
            four("UH_PCT_DN1_0T"),
            vec![("UH_PMT_001_0T", 3)],
            four("UH_PCT_DC1_0T"),
        ]
        .concat();
        assert_eq!(pairs(&tattoo_list(1, 6, &config_ab())), six);
    }

    /// 0x00804B48: only a list holding none alone takes the config's names, each in order with 0 to 3: a dwarf of another
    /// background and an unknown race do, a race with marks of its own never does.
    #[test]
    fn build_tattoo_list_takes_the_config_only_when_nothing_else() {
        let want = [vec![("", 0)], four("a"), four("b")].concat();
        for (race, background) in [(1, 1), (1, 3), (1, 4), (0, 0), (4, 1), (-1, 6)] {
            assert_eq!(
                pairs(&tattoo_list(race, background, &config_ab())),
                want,
                "race {race} background {background}"
            );
        }
        for (race, background) in [(3, 1), (2, 1), (2, 3), (1, 2), (1, 5)] {
            let list = tattoo_list(race, background, &config_ab());
            assert!(
                list.iter().all(|e| e.mask != "a" && e.mask != "b"),
                "race {race} background {background}"
            );
        }
    }

    /// 0x00804B48 over Load's (0x00802290) empty tattoos list, which holds one empty name: the fallback adds four empty
    /// masks, 0 to 3, five entries in all; a config list truly empty adds none.
    #[test]
    fn build_tattoo_list_with_no_config_tattoos_takes_the_one_empty_name() {
        let loaded = vec![String::new()];
        assert_eq!(
            pairs(&tattoo_list(1, 4, &loaded)),
            [("", 0), ("", 0), ("", 1), ("", 2), ("", 3)]
        );
        assert_eq!(pairs(&tattoo_list(1, 4, &[])), [("", 0)]);
    }

    /// A tattoo entry holds its own copy of the mask it is built with (0x007FEC70: wstring_copy into +0x00, 0x007FECB3):
    /// the config's list dropped after the build leaves the entries' masks as they were.
    #[test]
    fn a_tattoo_entry_keeps_its_own_copy_of_the_mask() {
        let mut config = vec!["mask_a".to_owned(), "mask_b".to_owned()];
        let list = tattoo_list(0, 0, &config);
        config[0].push_str("_changed");
        drop(config);
        let masks: Vec<&str> = list.iter().map(|e| e.mask.as_str()).collect();
        assert_eq!(
            masks,
            [
                "", "mask_a", "mask_a", "mask_a", "mask_a", "mask_b", "mask_b", "mask_b", "mask_b"
            ]
        );
    }

    /// A tattoo entry's component is the number it is built with, unchanged (0x007FEC70: e7 to +0x1C, 0x007FECBC): the
    /// config's masks carry 0 to 3 in turn, the Dalish elf's first mask 2, 3, 0, 1, the casteless mark 3 alone.
    #[test]
    fn a_tattoo_entry_keeps_the_component_it_is_given() {
        let config = vec!["m".to_owned()];
        let components = |list: &[TattooEntry]| list.iter().map(|e| e.component).collect::<Vec<_>>();
        assert_eq!(components(&tattoo_list(0, 0, &config)), [0, 0, 1, 2, 3]);
        assert_eq!(components(&tattoo_list(2, 1, &config)[..5]), [0, 2, 3, 0, 1]);
        assert_eq!(components(&tattoo_list(1, 2, &config)[..2]), [0, 3]);
    }

    /// A file headed `GFF V4.0` of `len` bytes (at least 8), the rest given by `fill`.
    fn gff(len: usize, fill: u8) -> Vec<u8> {
        let mut data = vec![fill; len];
        data[0..4].copy_from_slice(&HEAD_PRESET_MAGIC);
        data[4..8].copy_from_slice(&HEAD_PRESET_VERSION);
        data
    }

    /// 0x0080AB80: a name that finds no file (JZ 0x0080ABD0) loads nothing.
    #[test]
    fn load_head_preset_by_name_loads_nothing_when_no_file_is_found() {
        assert_eq!(load_head_preset_by_name(None), None);
    }

    /// 0x0080AB80: a file with no data (JZ 0x0080ABEC) loads nothing.
    #[test]
    fn load_head_preset_by_name_loads_nothing_from_an_empty_file() {
        assert_eq!(load_head_preset_by_name(Some(&[])), None);
    }

    /// 0x0080AB80: a file no longer than its header (CMP ESI,0x1C; JBE 0x0080ABEE) loads nothing, headed GFF V4.0 or not;
    /// one byte more passes.
    #[test]
    fn load_head_preset_by_name_needs_more_than_the_header() {
        assert_eq!(HEAD_PRESET_HEADER_SIZE, 0x1C);
        assert_eq!(load_head_preset_by_name(Some(&gff(HEAD_PRESET_HEADER_SIZE, 0))), None);
        assert_eq!(load_head_preset_by_name(Some(&gff(8, 0))), None);
        assert_eq!(load_head_preset_by_name(Some(b"GFF ")), None);
        let one_more = gff(HEAD_PRESET_HEADER_SIZE + 1, 0);
        assert_eq!(load_head_preset_by_name(Some(&one_more)), Some(one_more.as_slice()));
    }

    /// 0x0080AB80: the first dword must be 0x20464647, `GFF ` (0x0080ABF3).
    #[test]
    fn load_head_preset_by_name_needs_the_gff_magic() {
        assert_eq!(HEAD_PRESET_MAGIC, *b"GFF ");
        let mut data = gff(0x40, 0);
        data[0..4].copy_from_slice(b"GFF4");
        assert_eq!(load_head_preset_by_name(Some(&data)), None);
        data[0..4].copy_from_slice(b"gff ");
        assert_eq!(load_head_preset_by_name(Some(&data)), None);
    }

    /// 0x0080AB80: the second dword must be 0x302E3456, `V4.0` (0x0080ABFB): a GFF V3.2 or V4.1 file loads nothing.
    #[test]
    fn load_head_preset_by_name_needs_version_4_0() {
        assert_eq!(HEAD_PRESET_VERSION, *b"V4.0");
        let mut data = gff(0x40, 0);
        data[4..8].copy_from_slice(b"V3.2");
        assert_eq!(load_head_preset_by_name(Some(&data)), None);
        data[4..8].copy_from_slice(b"V4.1");
        assert_eq!(load_head_preset_by_name(Some(&data)), None);
    }

    /// 0x0080AB80: a file that passes is loaded as it is (its root struct to LoadHeadPresetFile, 0x0080AC1B); nothing past
    /// the first eight bytes is looked at, the platform and file type included.
    #[test]
    fn load_head_preset_by_name_loads_any_gff_v4_0_file_past_the_header() {
        let mut data = gff(0x30, 0xAB);
        data[8..12].copy_from_slice(b"X360");
        data[12..16].copy_from_slice(b"NOPE");
        assert_eq!(load_head_preset_by_name(Some(&data)), Some(data.as_slice()));
        let zeros = gff(0x30, 0);
        assert_eq!(load_head_preset_by_name(Some(&zeros)), Some(zeros.as_slice()));
    }

    fn heads() -> Vec<String> {
        ["p0", "p1", "p2"].iter().map(|s| (*s).to_owned()).collect()
    }

    /// 0x0080AC50: the value is cut to a whole number under a truncating control word (0x0080ACCB, FISTP 0x0080ACE6), not
    /// rounded: 1.7 picks entry 1, 0.9 entry 0.
    #[test]
    fn load_head_preset_cuts_the_value_not_rounds_it() {
        let h = heads();
        assert_eq!(load_head_preset(1.7, &h), "p1");
        assert_eq!(load_head_preset(0.9, &h), "p0");
        assert_eq!(load_head_preset(2.5, &h), "p2");
    }

    /// 0x0080AC50: a whole value inside the list picks that entry (0x0080AD1C).
    #[test]
    fn load_head_preset_picks_the_entry_at_a_whole_value() {
        let h = heads();
        assert_eq!(load_head_preset(0.0, &h), "p0");
        assert_eq!(load_head_preset(1.0, &h), "p1");
        assert_eq!(load_head_preset(2.0, &h), "p2");
    }

    /// 0x0080AC50: a whole part at or past the count gives the empty name (JNC 0x0080AD0E -> s_default 0x0080AD21).
    #[test]
    fn load_head_preset_past_the_end_gives_the_empty_name() {
        let h = heads();
        assert_eq!(load_head_preset(3.0, &h), "");
        assert_eq!(load_head_preset(3.9, &h), "");
        assert_eq!(load_head_preset(100.0, &h), "");
    }

    /// 0x0080AC50: a negative whole part is compared unsigned (0x0080ACEA, 0x0080AD0E), so it gives the empty name, not entry 0.
    #[test]
    fn load_head_preset_below_minus_one_gives_the_empty_name() {
        let h = heads();
        assert_eq!(load_head_preset(-1.0, &h), "");
        assert_eq!(load_head_preset(-2.5, &h), "");
    }

    /// 0x0080AC50: a value between -1 and 0 cuts to 0 and picks the first entry (0x0080ACE6).
    #[test]
    fn load_head_preset_between_minus_one_and_zero_picks_the_first() {
        let h = heads();
        assert_eq!(load_head_preset(-0.5, &h), "p0");
        assert_eq!(load_head_preset(-0.999, &h), "p0");
    }

    /// 0x0080AC50: an empty list gives the empty name whatever the value (0x0080ACF2).
    #[test]
    fn load_head_preset_with_no_heads_gives_the_empty_name() {
        for v in [0.0, 1.0, -0.5, f32::NAN] {
            assert_eq!(load_head_preset(v, &[]), "");
        }
    }

    /// 0x0080AC50: NaN or a value outside the 64-bit integers stores the integer indefinite (FISTP 0x0080ACE6), whose low
    /// dword (0x0080ACEA) 0 picks the first entry.
    #[test]
    fn load_head_preset_out_of_range_picks_the_first() {
        let h = heads();
        assert_eq!(load_head_preset(f32::NAN, &h), "p0");
        assert_eq!(load_head_preset(f32::INFINITY, &h), "p0");
        assert_eq!(load_head_preset(f32::NEG_INFINITY, &h), "p0");
        assert_eq!(load_head_preset(1.0e30, &h), "p0");
        assert_eq!(load_head_preset(-1.0e30, &h), "p0");
    }

    /// 0x0080AC50: only the low dword of the 64-bit whole number is compared (0x0080ACEA): 2^32 picks entry 0.
    #[test]
    fn load_head_preset_keeps_the_low_dword() {
        let h = heads();
        assert_eq!(load_head_preset(4_294_967_296.0, &h), "p0");
        // -2^32 is 0xFFFFFFFF_00000000: low dword 0.
        assert_eq!(load_head_preset(-4_294_967_296.0, &h), "p0");
    }

    /// A slider the build finds: shown 0.5, kept 0.25.
    fn built_slider(id: u8) -> Slider {
        Slider {
            id,
            name: String::new(),
            group: 0,
            value: 0.5,
            stored: 0.25,
            min: -1.0,
            max: 1.0,
            integral: false,
        }
    }

    /// Every slider a beard zeroes, then the eye spacing (4) and the beard (0x2A): none of the last two is zeroed.
    fn build_sliders() -> Vec<Slider> {
        BEARD_ZEROED
            .iter()
            .copied()
            .chain([4, BEARD_SLIDER])
            .map(built_slider)
            .collect()
    }

    fn value_path(at: usize) -> String {
        format!("GUICharGen.AppearanceSliders.{at}.Value")
    }

    /// The movie's values: every slider written as moved to -0.75.
    fn all_written(sliders: &[Slider]) -> std::collections::HashMap<String, String> {
        (0..sliders.len())
            .map(|at| (value_path(at), "-0.75".to_string()))
            .collect()
    }

    /// 0x007C130E: the build's setters with a beard put 0 into each of the thirteen mouth, cheek, chin and jaw sliders (the
    /// weight of 0 kept, 0 shown, the movie's value let go) and into no other.
    #[test]
    fn command_create_morph_execute_beard_zeroes_the_thirteen_sliders() {
        let rg = 0;
        let mut sliders = build_sliders();
        let mut written = all_written(&sliders);
        command_create_morph_execute(&mut sliders, &mut written, rg, true);
        for (at, s) in sliders.iter().enumerate() {
            if BEARD_ZEROED.contains(&s.id) {
                assert_eq!(s.value, 0.0, "slider {:#x}", s.id);
                assert_eq!(s.stored, weight(rg, s.id, 0.0), "slider {:#x}", s.id);
                assert!(!written.contains_key(&value_path(at)), "slider {:#x}", s.id);
            } else {
                assert_eq!(*s, built_slider(s.id));
                assert_eq!(written.get(&value_path(at)).map(String::as_str), Some("-0.75"));
            }
        }
    }

    /// 0x007C12F5, 0x007C1316 and 0x00802BF7: the building byte keeps the build's own setters from queueing another head,
    /// so the head stands made from the sliders as the build left them: no zeroed slider is in the list, and the moved
    /// sliders read again are that list.
    #[test]
    fn command_create_morph_execute_beard_setters_ask_for_no_other_head() {
        let mut sliders = build_sliders();
        let mut written = all_written(&sliders);
        let before = moved(&sliders, &written);
        assert!(before.iter().any(|(id, _)| BEARD_ZEROED.contains(id)));
        let made = command_create_morph_execute(&mut sliders, &mut written, 0, true);
        assert!(made.iter().all(|(id, _)| !BEARD_ZEROED.contains(id)));
        assert_eq!(moved(&sliders, &written), made);
    }

    /// 0x007C130E: with no beard the build's setters are not called: no slider and no written value changes, and the head
    /// stands made from the moved sliders as they were.
    #[test]
    fn command_create_morph_execute_without_a_beard_changes_nothing() {
        let mut sliders = build_sliders();
        let mut written = all_written(&sliders);
        let before = moved(&sliders, &written);
        let made = command_create_morph_execute(&mut sliders, &mut written, 0, false);
        assert_eq!(sliders, build_sliders());
        assert_eq!(written, all_written(&sliders));
        assert_eq!(made, before);
        assert_eq!(made.len(), sliders.len());
    }

    /// 0x007C130E: a slider the movie moved that the beard does not zero stays in what the head is made from, with its
    /// value, so only a later move of it asks for a new head.
    #[test]
    fn command_create_morph_execute_keeps_the_other_moved_sliders() {
        let mut sliders = build_sliders();
        let mut written = all_written(&sliders);
        let made = command_create_morph_execute(&mut sliders, &mut written, 0, true);
        assert_eq!(made, vec![(4, -0.75), (BEARD_SLIDER, -0.75)]);
        written.insert(value_path(BEARD_ZEROED.len()), "0.3".to_string());
        assert_ne!(moved(&sliders, &written), made);
    }

    /// The morph config's lists a build reads: the beards and the three make-up colour lists, each its own entries.
    fn recipe_lists(kind: &str) -> &'static [String] {
        use std::sync::OnceLock;
        static LISTS: OnceLock<Vec<(&'static str, Vec<String>)>> = OnceLock::new();
        let lists = LISTS.get_or_init(|| {
            let of = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
            vec![
                ("beards", of(&["", "beard_a"])),
                ("blush_makeup_colors", of(&["blush_0", "blush_1"])),
                ("eyes_makeup_colors", of(&["eyes_0"])),
                ("lip_makeup_colors", of(&["lip_0", "lip_1"])),
            ]
        });
        lists
            .iter()
            .find(|(k, _)| *k == kind)
            .map_or(&[][..], |(_, l)| l.as_slice())
    }

    fn no_lists(_: &str) -> &'static [String] {
        &[]
    }

    /// A recipe's targets read by name without case, 0 for one it lacks (`GetMorphTargetWeight` 0x007FF610).
    fn holding<'a>(models: &'a [(&'static str, f32)]) -> impl Fn(&str) -> f32 + 'a {
        move |name: &str| {
            models
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(name))
                .map_or(0.0, |(_, w)| *w)
        }
    }

    fn no_intensity(_: u8) -> Option<f32> {
        None
    }

    /// A racial type that is not an elf's ([`RACIAL_ELF`]).
    const HUMAN: i32 = RACIAL_HUMAN;

    #[test]
    fn build_morph_recipe_beard_takes_out_targets_above_the_threshold_either_way() {
        let models = [
            ("UH_SHP_01a_0", 0.5),
            ("UH_JAW_11a_0", -0.5),
            ("UH_CHM_07a_0", BEARD_TARGET_THRESHOLD * 2.0),
            ("UH_CHM_08a_0", -BEARD_TARGET_THRESHOLD * 2.0),
        ];
        let (out, _) = build_morph_recipe("beard_a", holding(&models), true, HUMAN, &recipe_lists, no_intensity);
        assert_eq!(
            out,
            vec!["UH_SHP_01a_0", "UH_CHM_07a_0", "UH_CHM_08a_0", "UH_JAW_11a_0"]
        );
    }

    #[test]
    fn build_morph_recipe_leaves_targets_within_the_threshold() {
        let models = [
            ("UH_SHP_01a_0", BEARD_TARGET_THRESHOLD),
            ("UH_SHP_02a_0", -BEARD_TARGET_THRESHOLD),
            ("UH_CHM_07a_0", 0.0),
        ];
        let (out, _) = build_morph_recipe("beard_a", holding(&models), true, HUMAN, &recipe_lists, no_intensity);
        assert!(out.is_empty());
    }

    #[test]
    fn build_morph_recipe_without_a_beard_part_takes_nothing_out() {
        let models: Vec<(&'static str, f32)> = BEARDLESS.iter().map(|n| (*n, 1.0)).collect();
        let (out, _) = build_morph_recipe("", holding(&models), true, HUMAN, &recipe_lists, no_intensity);
        assert!(out.is_empty());
        let (out, _) = build_morph_recipe("beard_a", holding(&models), true, HUMAN, &recipe_lists, no_intensity);
        assert_eq!(out, BEARDLESS.to_vec());
    }

    /// `GetMorphTargetWeight` 0x007FF610 is asked once for each of the table's names, in its order; a recipe holding a
    /// target under another case is found by the reader, and one it lacks reads 0 and stays out of the list.
    #[test]
    fn build_morph_recipe_reads_each_target_by_name_without_case() {
        let models = [("uh_jaw_01a_0", 0.5), ("UH_NOT_LISTED", 0.5)];
        let asked = std::cell::RefCell::new(Vec::new());
        let read = holding(&models);
        let held = |name: &str| {
            asked.borrow_mut().push(name.to_string());
            read(name)
        };
        let (out, _) = build_morph_recipe("beard_a", held, true, HUMAN, &recipe_lists, no_intensity);
        assert_eq!(out, vec!["UH_JAW_01a_0"]);
        assert_eq!(*asked.borrow(), BEARDLESS.map(String::from).to_vec());
    }

    /// The table at 0x00809A81: mesh 1 for the two UEM_ targets, 2 for the two ULM_, 0 for the rest; the target set to 0
    /// with keep false gives its weight back to that base.
    #[test]
    fn build_morph_recipe_takes_targets_out_through_their_meshs_base() {
        let models: Vec<(&'static str, f32)> = BEARDLESS.iter().map(|n| (*n, 0.5)).collect();
        let (out, _) = build_morph_recipe("beard_a", holding(&models), true, HUMAN, &recipe_lists, no_intensity);
        let bases: Vec<&str> = out.iter().map(|n| slider_base_of(n)).collect();
        for (name, base) in out.iter().zip(&bases) {
            let want = match *name {
                "UEM_CHM_08a_0" | "UEM_CEF_01a_0" => "UH_UEM_BASa_0",
                "ULM_CHM_08a_0" | "ULM_CEF_01a_0" => "UH_ULM_BASa_0",
                _ => "UH_UHM_BASa_0",
            };
            assert_eq!(*base, want, "{name}");
        }
        assert_eq!(slider_base_weight(-0.5, 0.5, 0.0), 0.0);
    }

    #[test]
    fn build_morph_recipe_man_has_his_makeup_set_to_none() {
        let intensity = |id: u8| match id {
            0x2F => Some(0.25),
            0x31 => Some(0.5),
            _ => None,
        };
        let (_, edits) = build_morph_recipe("", holding(&[]), true, HUMAN, &recipe_lists, intensity);
        let mask = "mml_vTintMaskColours";
        assert_eq!(
            edits,
            vec![
                Edit::Tint(5, "blush_0".into()),
                Edit::Value(FACE_NODE, mask, 2, 0.25),
                Edit::Tint(4, "eyes_0".into()),
                Edit::Value(FACE_NODE, mask, 1, 1.0),
                Edit::Tint(1, "lip_0".into()),
                Edit::Value(FACE_NODE, mask, 0, 0.5),
            ]
        );
        let (_, edits) = build_morph_recipe("", holding(&[]), true, HUMAN, &no_lists, intensity);
        assert_eq!(
            edits,
            vec![
                Edit::Tint(5, String::new()),
                Edit::Value(FACE_NODE, mask, 2, 0.0),
                Edit::Tint(4, String::new()),
                Edit::Value(FACE_NODE, mask, 1, 0.0),
                Edit::Tint(1, String::new()),
                Edit::Value(FACE_NODE, mask, 0, 0.0),
            ]
        );
    }

    #[test]
    fn build_morph_recipe_man_keeps_his_beard_part() {
        let (_, edits) = build_morph_recipe("beard_a", holding(&[]), true, HUMAN, &recipe_lists, no_intensity);
        assert!(edits.iter().all(|e| !matches!(e, Edit::Part(..))));
    }

    #[test]
    fn build_morph_recipe_woman_has_her_beard_set_to_the_first() {
        let (_, edits) = build_morph_recipe("", holding(&[]), false, HUMAN, &recipe_lists, no_intensity);
        assert_eq!(edits[0], Edit::Part(BEARD_PART, String::new()));
        assert!(edits.iter().all(|e| !matches!(e, Edit::Tint(..))));
        let beards_first = |kind: &str| -> &'static [String] {
            static FIRST: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
            if kind == "beards" {
                FIRST.get_or_init(|| vec!["beard_x".into()]).as_slice()
            } else {
                &[]
            }
        };
        let (_, edits) = build_morph_recipe("", holding(&[]), false, HUMAN, &beards_first, no_intensity);
        assert_eq!(edits[0], Edit::Part(BEARD_PART, "beard_x".into()));
        let (_, edits) = build_morph_recipe("", holding(&[]), false, HUMAN, &no_lists, no_intensity);
        assert_eq!(edits[0], Edit::Part(BEARD_PART, String::new()));
    }

    fn stubble_edits(edits: &[Edit]) -> Vec<Edit> {
        edits
            .iter()
            .filter(|e| matches!(e, Edit::Value(_, p, _, _) if *p == FACIAL_HAIR_WEIGHTS))
            .cloned()
            .collect()
    }

    #[test]
    fn build_morph_recipe_woman_and_elf_man_lose_the_stubble() {
        let want: Vec<Edit> = (4..8)
            .map(|c| Edit::Value(FACE_NODE, FACIAL_HAIR_WEIGHTS, c, 0.0))
            .collect();
        for racial_type in [0, HUMAN, RACIAL_ELF, 3] {
            let (_, edits) = build_morph_recipe("", holding(&[]), false, racial_type, &recipe_lists, no_intensity);
            assert_eq!(stubble_edits(&edits), want);
            assert_eq!(edits.last(), want.last());
        }
        let (_, edits) = build_morph_recipe("", holding(&[]), true, RACIAL_ELF, &recipe_lists, no_intensity);
        assert_eq!(stubble_edits(&edits), want);
        assert_eq!(edits.len(), 6 + 4);
    }

    #[test]
    fn build_morph_recipe_non_elf_man_keeps_the_stubble() {
        for racial_type in [0, HUMAN, 3] {
            let (_, edits) = build_morph_recipe("", holding(&[]), true, racial_type, &recipe_lists, no_intensity);
            assert!(stubble_edits(&edits).is_empty());
        }
    }

    #[test]
    fn build_morph_recipe_tests_the_beard_before_a_womans_setters() {
        let models = [("UH_JAW_01a_0", 0.5)];
        let (out, edits) = build_morph_recipe("beard_a", holding(&models), false, HUMAN, &recipe_lists, no_intensity);
        assert_eq!(out, vec!["UH_JAW_01a_0"]);
        assert_eq!(edits[0], Edit::Part(BEARD_PART, String::new()));
    }

    /// `QueueMorphUpdate` (0x00802BF0, 0x00802C1E on): once a head is built (the create command started, +4), a setter asks
    /// for a new one. The head stands made from [`moved`]'s list, and a slider moved after it makes that list differ.
    #[test]
    fn queue_morph_update_a_move_after_the_build_asks_for_a_new_head() {
        let sliders = vec![built_slider(0), built_slider(4)];
        let mut written = std::collections::HashMap::new();
        let made = moved(&sliders, &written);
        assert!(made.is_empty());
        written.insert(value_path(1), "-0.2".to_string());
        let now = moved(&sliders, &written);
        assert_ne!(now, made);
        assert_eq!(now, vec![(4, -0.2)]);
    }

    /// `QueueMorphUpdate` (0x00802BF0): while a create command for the same hero waits unstarted, a setter queues nothing
    /// (0x00802C18), so several moves give one head, made from where all the sliders stand when it is built: [`moved`]
    /// reads each slider's last value, once.
    #[test]
    fn queue_morph_update_folds_moves_before_the_build_into_one_head() {
        let sliders = vec![built_slider(0), built_slider(4)];
        let mut written = std::collections::HashMap::new();
        written.insert(value_path(0), "0.2".to_string());
        written.insert(value_path(1), "0.3".to_string());
        written.insert(value_path(0), "-0.4".to_string());
        assert_eq!(moved(&sliders, &written), vec![(0, -0.4), (4, 0.3)]);
    }

    /// A config for the read-back: each list's entries named by a prefix and their place, the hairs `h_a`, `h_b`, `h_a`,
    /// `h_a` of cuts 0, 0, 2, 3, and the tattoos `t` twice.
    fn recipe_config() -> Config {
        let names = |p: &str, n: usize| (0..n).map(|i| format!("{p}{i}")).collect::<Vec<_>>();
        let strings = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let mut lists = Vec::new();
        for rg in 0..6u8 {
            lists.push(("heads".to_owned(), Some(rg), names("p", 1)));
            lists.push(("hairs".to_owned(), Some(rg), strings(&["h_a", "h_b", "h_a", "h_a"])));
            lists.push(("hair_cuts".to_owned(), Some(rg), strings(&["0", "0", "2", "3"])));
            lists.push(("beards".to_owned(), Some(rg), names("b", 3)));
        }
        for (kind, prefix, n) in [
            ("hair_colors", "hc", 3),
            ("skin_colors", "s", 6),
            ("eyes_colors", "y", 6),
            ("eyes_makeup_colors", "m", 6),
            ("blush_makeup_colors", "c", 6),
            ("lip_makeup_colors", "l", 6),
            ("brow_stubble_colors", "bs", 8),
            ("tattoo_colors", "tc", 4),
            ("skins", "k", 3),
        ] {
            lists.push((kind.to_owned(), None, names(prefix, n)));
        }
        lists.push(("tattoos".to_owned(), None, strings(&["t", "t"])));
        Config { lists }
    }

    /// The sliders' first values (`stored`) read back from a preset's recipe by `sliders` (0x00805F20).
    struct Read(Vec<Slider>);

    impl Read {
        fn of(race: i32, gender: i32, background: i32, head: &PresetHead) -> Self {
            let c = recipe_config();
            let label = |id: u32| id.to_string();
            Read(sliders(
                &c.lists(race_gender(race, gender)),
                race,
                gender,
                background,
                Some(head),
                &[],
                0.0,
                &label,
            ))
        }

        fn get(&self, id: u8) -> Option<f32> {
            self.0.iter().find(|s| s.id == id).map(|s| s.stored)
        }
    }

    fn read_recipe(race: i32, gender: i32, background: i32, head: &PresetHead) -> impl Fn(u8) -> Option<f32> + use<> {
        let read = Read::of(race, gender, background, head);
        move |id| read.get(id)
    }

    fn vectors(name: &str, v: &[[f32; 4]]) -> Vec<(String, Vec<[f32; 4]>)> {
        vec![(name.to_owned(), v.to_vec())]
    }

    /// `ReadSlidersFromRecipe` (0x00805F20, 0x00805F6F on): a pair slider reads back as its positive target's weight less
    /// its negative one's, the targets found without case (`FindMorphTarget` 0x007FF570), an absent one 0; Cheek Shallow /
    /// Full (0xD) has only its positive target.
    #[test]
    fn read_sliders_from_recipe_pairs() {
        let models = vec![
            ("uh_mth_14A_0".to_owned(), 0.5),
            ("UH_MTH_05a_0".to_owned(), 0.2),
            ("UH_CHK_07a_0".to_owned(), 0.4),
            ("UH_NOS_02a_0".to_owned(), 0.3),
        ];
        let read = read_back(0, &models);
        let of = |id: u8| read.iter().find(|(i, _)| *i == id).map(|(_, w)| *w);
        assert!(near(of(0).unwrap(), 0.3));
        assert!(near(of(0xD).unwrap(), 0.4));
        assert!(near(of(0x1D).unwrap(), -0.3));
        assert_eq!(of(0x21), Some(0.0));
    }

    /// `ReadSlidersFromRecipe` (0x00805F6F to 0x00806E6B): each pair slider is its first-read target's weight less its
    /// second's, in the exe's order per store (+0x1F8 + 4 * id); the eyes' sliders read only the face's `UHM_` targets.
    #[test]
    fn read_sliders_from_recipe_pairs_follow_the_exe_order() {
        let pairs: [(u8, &str, &str); 27] = [
            (0, "UH_MTH_14a_0", "UH_MTH_05a_0"),
            (1, "UH_MTH_07a_0", "UH_MTH_08a_0"),
            (2, "UH_MTH_17a_0", "UH_MTH_11a_0"),
            (3, "UH_MTH_13a_0", "UH_MTH_12a_0"),
            (4, "UHM_EYE_08a_0", "UHM_EYE_03a_0"),
            (5, "UHM_EYE_20a_0", "UHM_EYE_19a_0"),
            (6, "UHM_EYE_06a_0", "UHM_EYE_09a_0"),
            (0xB, "UH_CHK_06a_0", "UH_CHK_01a_0"),
            (0xC, "UH_CHK_03a_0", "UH_CHK_02a_0"),
            (0xE, "UH_CHK_08a_0", "UH_CHK_13a_0"),
            (0x10, "UH_BRW_01a_0", "UH_BRW_02a_0"),
            (0x11, "UH_BRW_04a_0", "UH_BRW_05a_0"),
            (0x12, "UH_JAW_06a_0", "UH_JAW_02a_0"),
            (0x13, "UH_JAW_04a_0", "UH_JAW_03a_0"),
            (0x14, "UH_JAW_07a_0", "UH_JAW_05a_0"),
            (0x15, "UH_JAW_10a_0", "UH_JAW_09a_0"),
            (0x16, "UH_NOS_08a_0", "UH_NOS_07a_0"),
            (0x17, "UH_NOS_10a_0", "UH_NOS_09a_0"),
            (0x18, "UH_NOS_18a_0", "UH_NOS_11a_0"),
            (0x19, "UH_NOS_35a_0", "UH_NOS_36a_0"),
            (0x1A, "UH_NOS_15a_0", "UH_NOS_13a_0"),
            (0x1B, "UH_NOS_34a_0", "UH_NOS_33a_0"),
            (0x1C, "UH_NOS_37a_0", "UH_NOS_38a_0"),
            (0x1D, "UH_NOS_01a_0", "UH_NOS_02a_0"),
            (0x1F, "UH_EAR_06a_0", "UH_EAR_01a_0"),
            (0x20, "UH_EAR_03a_0", "UH_EAR_05a_0"),
            (0x21, "UH_NEC_03a_0", "UH_NEC_02a_0"),
        ];
        for (id, plus, minus) in pairs {
            let models = vec![(plus.to_owned(), 0.7), (minus.to_owned(), 0.2)];
            let read = read_back(0, &models);
            let v = read.iter().find(|(i, _)| *i == id).map(|(_, w)| *w).unwrap();
            assert!(near(v, 0.5), "slider {id:#x}: {v}");
        }
        // Slider 4 is read from UHM_EYE_08a_0 and UHM_EYE_03a_0 alone (the strings 0x00806158 and 0x0080614A
        // construct): the eye mesh's UEM_ and lash mesh's ULM_ targets of the same shape give it 0.
        let models = vec![("UEM_EYE_08a_0".to_owned(), 0.7), ("ULM_EYE_03a_0".to_owned(), 0.2)];
        let read = read_back(0, &models);
        assert_eq!(read.iter().find(|(i, _)| *i == 4).map(|(_, w)| *w), Some(0.0));
    }

    /// `ReadSlidersFromRecipe` (0x00806574, 0x00806621): Cheek Shallow / Full (0xD) and Cheek Width (0xF) are their one
    /// target's weight, nothing taken from it.
    #[test]
    fn read_sliders_from_recipe_single_cheek_targets() {
        let models = vec![
            ("UH_CHK_07a_0".to_owned(), 0.4),
            ("UH_CHK_04a_0".to_owned(), 0.6),
            ("UH_CHK_01a_0".to_owned(), 0.9),
        ];
        let read = read_back(0, &models);
        let of = |id: u8| read.iter().find(|(i, _)| *i == id).map(|(_, w)| *w);
        assert_eq!(of(0xD), Some(0.4));
        assert_eq!(of(0xF), Some(0.6));
    }

    /// `ReadSlidersFromRecipe` (0x00806CB0, 0x00806CF6): the nose walks as many shapes as `GetNoseShapeCount` gives the
    /// race and gender: an elf man's fifth is read, a woman's list stops at four.
    #[test]
    fn read_sliders_from_recipe_nose_shape_by_race_and_gender() {
        let nose = |rg: u8, name: &str| {
            read_back(rg, &[(name.to_owned(), 0.5)])
                .into_iter()
                .find(|(id, _)| *id == 0x1E)
                .map(|(_, v)| v)
        };
        assert_eq!(nose(4, "UH_CEM_01a_0"), Some(5.0));
        assert_eq!(nose(1, "UH_CHF_03a_0"), Some(4.0));
        assert_eq!(nose(1, "UH_CHM_01a_0"), Some(0.0));
    }

    /// `GetListIndex` (0x007FFB70, `VectorIndexOf`): a colour listed twice reads its first place.
    #[test]
    fn read_sliders_from_recipe_colour_takes_first_place() {
        let mut c = recipe_config();
        for (kind, _, names) in &mut c.lists {
            if kind == "skin_colors" {
                *names = ["s0", "x", "s2", "x"].iter().map(|s| (*s).to_owned()).collect();
            }
        }
        let tints = vec!["x".to_owned()];
        let head = PresetHead {
            tints: &tints,
            ..Default::default()
        };
        let label = |id: u32| id.to_string();
        let out = sliders(&c.lists(race_gender(3, 1)), 3, 1, 5, Some(&head), &[], 0.0, &label);
        assert_eq!(out.iter().find(|s| s.id == 0x2D).map(|s| s.stored), Some(1.0));
    }

    /// `ReadSlidersFromRecipe` (0x00807539 to 0x00807639): a hair named in the list but of another cut, or not named at
    /// all, reads 0, the value the editor's reset left.
    #[test]
    fn read_sliders_from_recipe_hair_unmatched_reads_zero() {
        let hair = |name: &str, weights: &[[f32; 4]]| {
            let parts: Vec<String> = ["", "", name].iter().map(|s| (*s).to_owned()).collect();
            let hair = vectors("g_vFacialHairWeights", weights);
            let head = PresetHead {
                parts: &parts,
                hair_vectors: &hair,
                ..Default::default()
            };
            read_recipe(3, 1, 5, &head)(0x29)
        };
        assert_eq!(hair("h_b", &[[0.0; 4], [0.0, 0.5, 0.0, 0.0]]), Some(0.0));
        assert_eq!(hair("h_z", &[]), Some(0.0));
    }

    /// `ReadSlidersFromRecipe` (0x00807500, 0x00807639, `GetHeroRaceGenderIndex` 0x007FDCF0): the hairs, cuts and beards
    /// read are the hero's race and gender's own lists.
    #[test]
    fn read_sliders_from_recipe_reads_the_heros_race_and_gender() {
        let strings = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let human = race_gender(3, 1);
        let dwarf = race_gender(1, 1);
        assert_ne!(human, dwarf);
        let mut c = recipe_config();
        c.lists
            .retain(|(k, g, _)| g.is_none() || !(k == "hairs" || k == "hair_cuts" || k == "beards"));
        for rg in 0..6u8 {
            let (hairs, beards) = if rg == dwarf {
                (["h_x", "h_y"], ["b_x", "b_y"])
            } else {
                (["h_y", "h_x"], ["b_y", "b_x"])
            };
            c.lists.push(("hairs".to_owned(), Some(rg), strings(&hairs)));
            c.lists.push(("hair_cuts".to_owned(), Some(rg), strings(&["0", "0"])));
            c.lists.push(("beards".to_owned(), Some(rg), strings(&beards)));
        }
        let parts = strings(&["", "", "h_y", "b_y"]);
        let head = PresetHead {
            parts: &parts,
            ..Default::default()
        };
        let label = |id: u32| id.to_string();
        let read = |race: i32| {
            let out = sliders(
                &c.lists(race_gender(race, 1)),
                race,
                1,
                5,
                Some(&head),
                &[],
                0.0,
                &label,
            );
            let of = |id: u8| out.iter().find(|s| s.id == id).map(|s| s.stored);
            (of(0x29), of(0x2A))
        };
        assert_eq!(read(1), (Some(1.0), Some(1.0)));
        assert_eq!(read(3), (Some(0.0), Some(0.0)));
    }

    /// `ReadSlidersFromRecipe` (0x00806CE4): the nose shape is 1 + the first of the race and gender's shapes whose face
    /// target weighs more than 0.001, 0 for none; 0.001 itself is not more.
    #[test]
    fn read_sliders_from_recipe_nose_shape() {
        let nose = |models: &[(&str, f32)]| {
            let models: Vec<(String, f32)> = models.iter().map(|(n, w)| ((*n).to_owned(), *w)).collect();
            read_back(0, &models)
                .into_iter()
                .find(|(id, _)| *id == 0x1E)
                .map(|(_, v)| v)
        };
        assert_eq!(nose(&[]), Some(0.0));
        assert_eq!(nose(&[("UH_CHM_01a_0", 0.5)]), Some(3.0));
        assert_eq!(nose(&[("UH_CHM_04a_0", 0.001), ("UH_CHM_06a_0", 0.002)]), Some(6.0));
    }

    /// `ReadSlidersFromRecipe` (0x00805F20): each colour is its tint's place in its list (`GetListIndex` 0x007FFB70), the
    /// blush's (tint 5) in `skin_colors` (config +0x1A0, 0x0080785C) as the skin's; a tint not in the list reads 0.
    #[test]
    fn read_sliders_from_recipe_colours() {
        let tints: Vec<String> = ["s2", "l3", "y4", "hc1", "m5", "s4", "tc2", "", "", "", "bs6"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        let head = PresetHead {
            tints: &tints,
            ..Default::default()
        };
        let read = read_recipe(3, 2, 5, &head);
        assert_eq!(read(0x2D), Some(2.0));
        assert_eq!(read(0x30), Some(3.0));
        assert_eq!(read(7), Some(4.0));
        assert_eq!(read(0x2B), Some(1.0));
        assert_eq!(read(8), Some(5.0));
        assert_eq!(read(0x2E), Some(4.0));
        assert_eq!(read(0x23), Some(2.0));
        assert_eq!(read(0x27), Some(6.0));
        // A blush tint from `blush_makeup_colors` is not in `skin_colors`.
        let mut tints = tints;
        tints[5] = "c1".to_owned();
        let head = PresetHead {
            tints: &tints,
            ..Default::default()
        };
        assert_eq!(read_recipe(3, 2, 5, &head)(0x2E), Some(0.0));
    }

    /// `ReadSlidersFromRecipe` (0x00807785, 0x00807647): the skin is FaceM1's `mml_tDiffuse` texture's place in `skins`, 0
    /// with no such texture; the beard is part 3's place in the hero's `beards`.
    #[test]
    fn read_sliders_from_recipe_skin_and_beard() {
        let textures = vec![("mml_tDiffuse".to_owned(), "k2".to_owned())];
        let parts: Vec<String> = ["", "", "", "b2"].iter().map(|s| (*s).to_owned()).collect();
        let head = PresetHead {
            parts: &parts,
            face_textures: &textures,
            ..Default::default()
        };
        let read = read_recipe(3, 1, 5, &head);
        assert_eq!(read(0x2C), Some(2.0));
        assert_eq!(read(0x2A), Some(2.0));
        assert_eq!(read_recipe(3, 1, 5, &PresetHead::default())(0x2C), Some(0.0));
    }

    /// `ReadSlidersFromRecipe` (0x008074C7 to 0x00807633): the hair is the first of the hero's hairs whose name is part 2
    /// and whose cut is 1 + the first of HairM1's `g_vFacialHairWeights` components 4 to 7 above 0 (0 for none); 0 where
    /// none is both.
    #[test]
    fn read_sliders_from_recipe_hair_takes_its_cut() {
        let hair = |name: &str, weights: &[[f32; 4]]| {
            let parts: Vec<String> = ["", "", name].iter().map(|s| (*s).to_owned()).collect();
            let hair = vectors("g_vFacialHairWeights", weights);
            let head = PresetHead {
                parts: &parts,
                hair_vectors: &hair,
                ..Default::default()
            };
            read_recipe(3, 1, 5, &head)(0x29)
        };
        assert_eq!(hair("h_a", &[]), Some(0.0));
        assert_eq!(hair("h_a", &[[0.0; 4], [0.0, 0.0, 0.4, 0.0]]), Some(3.0));
        assert_eq!(hair("h_a", &[[0.0; 4], [0.0, 0.1, 0.4, 0.0]]), Some(2.0));
        assert_eq!(hair("h_b", &[]), Some(1.0));
        assert_eq!(hair("h_b", &[[0.0; 4], [0.0, 0.0, 0.4, 0.0]]), Some(0.0));
    }

    /// `ReadSlidersFromRecipe` (0x00807A18, 0x0080636F, 0x00807909): the make-up's intensities are FaceM1's
    /// `mml_vTintMaskColours` components 0 lips, 1 eye shadow and 2 blush, each [`RECIPE_INTENSITY_DEFAULT`] where the
    /// recipe has none.
    #[test]
    fn read_sliders_from_recipe_make_up_intensities() {
        let face = vectors("mml_vTintMaskColours", &[[0.2, 0.3, 0.4, 0.0]]);
        let head = PresetHead {
            face_vectors: &face,
            ..Default::default()
        };
        let read = read_recipe(3, 2, 5, &head);
        assert_eq!(read(0x31), Some(0.2));
        assert_eq!(read(9), Some(0.3));
        assert_eq!(read(0x2F), Some(0.4));
        let read = read_recipe(3, 2, 5, &PresetHead::default());
        for id in [0x31, 9, 0x2F] {
            assert_eq!(read(id), Some(RECIPE_INTENSITY_DEFAULT), "slider {id:#x}");
        }
    }

    /// `ReadSlidersFromRecipe` (0x008071F4 to 0x008072C0): the eyebrows are the first of FaceM1's `g_vFacialHairWeights`
    /// components 0 to 3 above [`RECIPE_COMPONENT_SET`], [`NO_EYEBROWS`] for none.
    #[test]
    fn read_sliders_from_recipe_eyebrows() {
        let brows = |w: [f32; 4]| {
            let face = vectors("g_vFacialHairWeights", &[w]);
            let head = PresetHead {
                face_vectors: &face,
                ..Default::default()
            };
            read_recipe(3, 1, 5, &head)(0x25)
        };
        assert_eq!(brows([0.0, 1e-5, 0.9, 0.0]), Some(1.0));
        assert_eq!(brows([0.0, RECIPE_COMPONENT_SET, 0.0, 0.2]), Some(3.0));
        assert_eq!(brows([0.0; 4]), Some(NO_EYEBROWS));
        assert_eq!(read_recipe(3, 1, 5, &PresetHead::default())(0x25), Some(NO_EYEBROWS));
    }

    /// `ReadSlidersFromRecipe` (0x008072D0 to 0x008073B0): the stubble is FaceM1's `g_vFacialHairWeights` components 4 to 7
    /// above [`RECIPE_COMPONENT_SET`] as bits 0 to 3.
    #[test]
    fn read_sliders_from_recipe_stubble_bits() {
        let face = vectors(
            "g_vFacialHairWeights",
            &[[1.0; 4], [0.2, RECIPE_COMPONENT_SET, 1e-5, 0.0]],
        );
        let head = PresetHead {
            face_vectors: &face,
            ..Default::default()
        };
        assert_eq!(read_recipe(3, 1, 5, &head)(0x26), Some(5.0));
    }

    /// `ReadSlidersFromRecipe` (0x00806ED3 to 0x008070B4): with an `mml_tTattooMask` texture the tattoo is the last entry
    /// of the hero's list with that mask and the first of `mml_vTattooParameters`' components 0 to 3 above
    /// [`RECIPE_COMPONENT_SET`] (0 for none); with no texture, 0. A dwarf of background 4 takes the config's `t` twice.
    #[test]
    fn read_sliders_from_recipe_tattoo() {
        let tattoo = |race: i32, background: i32, mask: Option<&str>, params: &[[f32; 4]]| {
            let textures: Vec<(String, String)> = mask
                .map(|m| (TATTOO_MASK.to_owned(), m.to_owned()))
                .into_iter()
                .collect();
            let face = vectors(TATTOO_PARAMETERS, params);
            let head = PresetHead {
                face_textures: &textures,
                face_vectors: &face,
                ..Default::default()
            };
            read_recipe(race, 1, background, &head)(0x22)
        };
        // A human's list: 0 none, 1 to 4 H01's components 0 to 3, 5 to 8 H02's.
        assert_eq!(tattoo(3, 5, Some("UH_PCT_H02_0T"), &[[0.0, 0.7, 0.0, 0.0]]), Some(6.0));
        assert_eq!(tattoo(3, 5, Some("UH_PCT_H01_0T"), &[[0.0; 4]]), Some(1.0));
        assert_eq!(tattoo(3, 5, None, &[[0.0, 0.7, 0.0, 0.0]]), Some(0.0));
        assert_eq!(tattoo(3, 5, Some("UH_XXX_0T"), &[[0.7, 0.0, 0.0, 0.0]]), Some(0.0));
        // The dwarf's: 1 to 4 `t`, 5 to 8 `t` again; the last match.
        assert_eq!(tattoo(1, 4, Some("t"), &[[0.0, 0.7, 0.0, 0.0]]), Some(6.0));
    }

    /// `ReadSlidersFromRecipe` (0x00807185): the tattoo's intensity is the chosen component of `mml_vTattooParameters`
    /// (component 0 with no mask texture), [`RECIPE_INTENSITY_DEFAULT`] where the recipe has none.
    #[test]
    fn read_sliders_from_recipe_tattoo_intensity() {
        let intensity = |mask: bool, params: &[[f32; 4]]| {
            let textures: Vec<(String, String)> = if mask {
                vec![(TATTOO_MASK.to_owned(), "UH_PCT_H01_0T".to_owned())]
            } else {
                vec![]
            };
            let face = vectors(TATTOO_PARAMETERS, params);
            let head = PresetHead {
                face_textures: &textures,
                face_vectors: &face,
                ..Default::default()
            };
            read_recipe(3, 1, 5, &head)(0x24)
        };
        assert_eq!(intensity(true, &[[0.3, 0.0, 0.6, 0.0]]), Some(0.3));
        assert_eq!(intensity(true, &[[0.0, 0.0, 0.6, 0.0]]), Some(0.6));
        assert_eq!(intensity(false, &[[0.3, 0.0, 0.6, 0.0]]), Some(0.3));
        assert_eq!(intensity(true, &[]), Some(RECIPE_INTENSITY_DEFAULT));
    }
}
