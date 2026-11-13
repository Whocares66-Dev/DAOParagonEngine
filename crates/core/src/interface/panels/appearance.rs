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

/// The tint slots the tattoo colour fills (`GUIPaperdoll::SetTattooColor`, 0x00804F60: its entry of `tattoo_colors` into four
/// slots, +0xA8, +0xC4, +0xE0 and +0xFC of the recipe's tints, 0x1C each): 6 to 9. (DAOLib dev/CHARGEN.md says three, 6 to 8;
/// the code writes four.)
pub const TATTOO_TINT_SLOTS: [u32; 4] = [6, 7, 8, 9];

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

#[cfg(test)]
mod tests {
    use super::*;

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
}
