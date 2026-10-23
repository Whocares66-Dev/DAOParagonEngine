//! Character creation's appearance page (#165): the slider groups and the sliders its right panel lists
//! (`GUICharGen.AppearanceSliderGroups`, `GUICharGen.AppearanceSliders`), which the engine's GUIPaperdoll builds for the
//! hero's race and gender.
//!
//! What was taken from where:
//! - The movie (chargen.gfx, AppearanceSoundSetScene.as:240-278, 390-492): it counts the groups and lists each one's
//!   `.Name` and observes its `.Enabled`; for the group chosen it counts the sliders and, for each whose `.Group` is that
//!   group, reads `.Name`, `.Value`, `.Min`, `.Max` and `.Integral`, observes `.Value` and writes a moved slider's value to
//!   it (SetValue). Group 9 is the voice list (SoundSetList_mc, from the sound set tables), no sliders.
//! - The engine, read in the GOG exe (disassembly, DAOLib's tools/daoexe.py; DAOLib dev/CHARGEN.md, "The appearance sliders
//!   and chargenmorphcfg.xml"): the groups are made with their talk-table names in this order at 0x0073B81B (374691 Preset,
//!   374692, 374704, 374712, 374721, 374731, ...). 0x0080ADA0 builds the slider definitions, each an id, a talk-table label
//!   (374693 to 374757), a range, an integral flag and a getter and setter on the head; which it builds hangs on the
//!   creature (0x006A3650 at 0x0080C407: a male takes the beard and the stubble, a female the make-up). CharGenStartAppearance
//!   SceneMessage (0x00739D20) then adds them to the screen at 0x0073A0B1 to 0x0073A44C through 0x00739B10(id, group), which
//!   leaves an id 0x0080ADA0 did not build: that call list is the order and the groups here. The list sliders' ranges are
//!   chargenmorphcfg.xml's lists' counts (core's preset::ReadMorphConfig).
//! - The running game (Eluvian's `data` on the tree, 2026-10-22, after CharGenStartAppearanceScene, for a human male and
//!   female, an elf male and a dwarf male): the names, groups, ranges and integral flags as listed here, the same as read, and
//!   the first values the code below gives where it does not read them (marked inferred).
//!
//!
//! The head the sliders make (#172): the engine's editor, GUIPaperdoll's, read in the GOG exe (Ghidra over DAOrigins.exe).
//! - A preset is loaded by 0x0080AC50: the editor reset (0x00808040: the values 0, the intensities 1, eyebrows -1), the
//!   preset's parts, tints, targets and material values taken (0x00809F50), the sliders' values read back from them
//!   (0x00805F20), and the sliders' own targets taken out again (0x0080AB30, through 0x00808510 with every value 0), what is
//!   left kept as the preset's own (+0x1E8).
//! - A slider's value is kept as the engine stores it (+0x1F8 + 4 * id): a morph slider's as a target weight, `weight` here
//!   (0x007FEBB0, with the race and gender's scales of 0x007FDD00), shown to the movie through `shown` (0x007FE9E0); the
//!   others as the movie gives it.
//! - Every change queues CommandCreateMorph (0x00802BF0), which makes the head from a copy of the editor (0x007C11D0 ->
//!   0x00809980): the preset's own targets, each morph slider's pair of targets (0x00808510: its negative half's weight on
//!   one, its positive half's on the other), the eye and nose shapes (0x007FE330, 0x007FE650: one target of a race and
//!   gender's list, with its weight), then a beard takes the jaw and chin shapes out (the 18 targets at 0x00809980), a man
//!   loses the make-up, a woman the beard, and a woman or an elf the stubble. Core composes it (preset::ComposeHead) and the
//!   figure is made again with it.
//! - The list sliders' setters (hair, beard, colours, eyebrows, stubble, skin, make-up) are DAOLib dev/CHARGEN.md's table,
//!   "Choices and colours" (read), and their first values are read back as 0x00805F20 does: an entry's place in its list.
//!
//! Inferred, not read: that a pair slider's value read back is its positive target's weight less its negative one's (the
//! only inverse of the setter: 0x00805F20 subtracts one from the other); that the slider setters 0x00809980 calls on its copy
//! with a beard (0 into the mouth, cheek, chin and jaw sliders) change nothing of the head, the targets being written
//! before. Left: the tattoos (0x22 to 0x24: their list, the paperdoll's +0x2C4, is not read), the head swapped alone on the
//! figure (the engine's ApplyMorph keeps the figure and its animation; here the figure is made again).

use daolib_sys::{HeadPreset, Index, Morph, MorphConfig};

/// The groups, in the engine's order, by their talk-table names: Preset, Skin, Hair, Eyes, Nose, Mouth, Jaw / Cheeks,
/// Neck / Ears, Portrait, Voice (AppearanceSoundSetScene's PRESET_GROUP 0 and SOUNDSET_GROUP 9).
const GROUPS: [u32; 10] = [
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
/// female).
pub fn race_gender(race: i32, gender: i32) -> u8 {
    let female = u8::from(gender == 2);
    match race {
        1 => 2 + female,
        2 => 4 + female,
        _ => female,
    }
}

/// The head preset a race and gender is offered at a place of the Preset slider (the config's `heads`, the first
/// `HM_CPS_P01.mop`; 0x0080AC50 takes the entry at the slider's value).
pub fn preset(config: &MorphConfig, race: i32, gender: i32, at: usize) -> Option<String> {
    config.list("heads", race_gender(race, gender)).get(at).cloned()
}

/// The sliders the engine builds for a race and gender (0x0080ADA0), their first values read back from the head preset
/// (`preset` composed, `models` its targets; 0x00805F20) at place `at` of the Preset slider.
pub fn sliders(
    config: &MorphConfig,
    race: i32,
    gender: i32,
    preset: Option<&Morph>,
    models: &[(String, f32)],
    at: usize,
    name: &dyn Fn(u32) -> String,
) -> Vec<Slider> {
    let rg = race_gender(race, gender);
    let male = gender != 2;
    // A beard where the race and gender's beards list has more than its empty first entry (inferred: the engine's test of
    // "the race has beards" is not read); the stubble for a male not an elf (racial type 2; DAOLib dev/CHARGEN.md).
    let beards = male && config.list("beards", rg).len() > 1;
    let stubble = male && race != 2;
    // A list slider's top: its list's last entry.
    let top = |kind: &str| config.list(kind, rg).len().saturating_sub(1) as f32;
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
    // +0x2C4, the double at 0x00AF0EB0); that list is the config's tattoos (inferred: the game's 8.001 for nine).
    let tattoos = config.list("tattoos", rg).len() as f32;
    add(0x22, 374701, 1, 0.0, tattoos - 0.999, true);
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
    // Nose: the shapes' count (0x007FE610) is not read; 0 to 6 in the game for a human and a dwarf male (inferred for the
    // rest).
    add(0x1E, 374722, 4, 0.0, 6.0, true);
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
    // at 0x0073A43C but not built). The expression's top is 0x007FDC90's (inferred: the portrait expression clip's length;
    // 0.133333 in the game).
    add(0x32, 374751, 8, -30.0, 30.0, false);
    add(0x33, 374752, 8, -45.0, 45.0, false);
    add(0x34, 374753, 8, 0.5, 0.72, false);
    add(0x35, 374754, 8, -0.036, 0.036, false);
    add(0x36, 374755, 8, -0.02, 0.1, false);
    add(0x38, 374756, 8, 1.0, 20.0, true);
    add(0x39, 374757, 8, 0.0, 0.133_333, false);
    let read = read_back(rg, models);
    let beard = preset.and_then(|m| m.parts.get(3)).is_some_and(|b| !b.is_empty());
    for s in &mut out {
        if beard && BEARD_ZEROED.contains(&s.id) {
            s.stored = weight(rg, s.id, 0.0);
            s.value = 0.0;
        } else if s.id == 0x28 {
            s.stored = at as f32;
            s.value = s.stored;
        } else if let Some(stored) = read.iter().find(|(id, _)| *id == s.id).map(|(_, w)| *w) {
            s.stored = stored;
            s.value = shown(rg, s.id, stored);
        } else {
            s.stored = first_value(config, rg, s.id, preset);
            s.value = s.stored;
        }
    }
    out
}

/// A list slider's first value: the head preset's where it says it, as 0x00805F20 reads them back (an entry's place in its
/// list), else the game's first value (the portrait's distance 0.6, a tattoo's intensity 1, the backdrop 0) or 0. Inferred:
/// the portrait sliders' getters (on the paper creature's portrait settings) are not read; these are the values the game
/// showed for a new hero.
fn first_value(config: &MorphConfig, rg: u8, id: u8, preset: Option<&Morph>) -> f32 {
    // An entry's place in a list, by its name without case or extension.
    let place = |kind: &str, name: &str| -> f32 {
        let bare = |n: &str| n.rsplit_once('.').map_or(n, |(b, _)| b).to_ascii_lowercase();
        let name = bare(name);
        config
            .list(kind, rg)
            .iter()
            .position(|e| bare(e) == name)
            .map_or(0.0, |p| p as f32)
    };
    let tint = |slot: usize| preset.and_then(|m| m.tints.get(slot)).map_or("", String::as_str);
    let part = |slot: usize| preset.and_then(|m| m.parts.get(slot)).map_or("", String::as_str);
    let face = preset.and_then(|m| m.parameters.iter().find(|(n, _)| n.eq_ignore_ascii_case("FaceM1")));
    // A component of one of FaceM1's vector parameters, the vectors laid end to end.
    let component = |parameter: &str, at: usize| -> f32 {
        face.and_then(|(_, p)| p.vectors.iter().find(|(n, _)| n.eq_ignore_ascii_case(parameter)))
            .and_then(|(_, v)| v.get(at / 4).map(|v| v[at % 4]))
            .unwrap_or(0.0)
    };
    match id {
        0x2C => face
            .and_then(|(_, p)| p.textures.iter().find(|(n, _)| n.eq_ignore_ascii_case("mml_tDiffuse")))
            .map_or(0.0, |(_, t)| place("skins", t)),
        0x2D => place("skin_colors", tint(0)),
        0x30 => place("lip_makeup_colors", tint(1)),
        7 => place("eyes_colors", tint(2)),
        0x2B => place("hair_colors", tint(3)),
        8 => place("eyes_makeup_colors", tint(4)),
        0x2E => place("blush_makeup_colors", tint(5)),
        0x27 => place("brow_stubble_colors", tint(10)),
        0x29 => place("hairs", part(2)),
        0x2A => place("beards", part(3)),
        // The make-up's intensities: mml_vTintMaskColours' components 0 lips, 1 eye shadow, 2 blush.
        0x31 => component("mml_vTintMaskColours", 0),
        9 => component("mml_vTintMaskColours", 1),
        0x2F => component("mml_vTintMaskColours", 2),
        // The eyebrows: the one of g_vFacialHairWeights' components 0 to 3 that is set, -1 for none; the stubble: its
        // components 4 to 7 as bits 0 to 3.
        0x25 => (0..4)
            .find(|c| component("g_vFacialHairWeights", *c) > 0.5)
            .map_or(-1.0, |c| c as f32),
        0x26 => (0..4)
            .filter(|b| component("g_vFacialHairWeights", 4 + b) > 0.5)
            .map(|b| (1 << b) as f32)
            .fold(0.0, |a, b| a + b),
        0x24 => 1.0,
        0x34 => 0.6,
        _ => 0.0,
    }
}

/// Each morph slider's targets, as 0x00808510 weighs them: the models its negative half moves and its positive half's (the
/// eyes' sliders move the face's, the eyes' and the lashes' meshes alike).
const PAIRS: [(u8, &[&str], &[&str]); 29] = [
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
const EYE_SHAPES: [[(&str, &str, f32); 4]; 6] = [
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

/// The nose shapes by race and gender (0x007FE650; as many as 0x007FE610 counts: 6, 4, 6, 6, 5, 6): the face's target of
/// each and its weight. The dwarf woman's list names UH_CDF_01a_0 twice, as the exe does.
const NOSE_SHAPES: [&[(&str, f32)]; 6] = [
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

/// The groups a beard turns off: Mouth and Jaw / Cheeks.
const BEARD_GROUPS: [usize; 2] = [5, 6];

/// The sliders a beard sets to 0 (0x00809980's setters with a beard: the mouth's, the cheeks', the chin's and the jaw's).
pub const BEARD_ZEROED: [u8; 13] = [0, 1, 2, 3, 0xB, 0xC, 0xD, 0xE, 0xF, 0x12, 0x13, 0x14, 0x15];

/// The targets a beard takes out of the head (0x00809980, with the beard's part set): the jaw and chin shapes.
const BEARDLESS: [&str; 18] = [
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

/// A morph slider's two scales for a race and gender (0x007FDD00): the weight of its negative half's end and of its
/// positive half's, 1 and 1 where the exe has none. The elf man's (4) falls through to the elf woman's for an id it does not
/// list, as the exe's switch does.
fn scales(rg: u8, id: u8) -> (f32, f32) {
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
fn flags(id: u8) -> (bool, bool) {
    (id == 0xD, id != 0x20)
}

/// Whether a slider is one of the morph weights (0 to 0x21 but the eye colour, the eye shadow, the eye shape and the nose
/// shape).
fn is_weight(id: u8) -> bool {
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
fn read_back(rg: u8, models: &[(String, f32)]) -> Vec<(u8, f32)> {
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

/// A list's entry at a slider's value, "" past its end.
pub fn entry_of(config: &MorphConfig, kind: &str, rg: u8, at: f32) -> String {
    config
        .list(kind, rg)
        .get(at.round().max(0.0) as usize)
        .cloned()
        .unwrap_or_default()
}

/// What the head is made from: the race and gender, the preset's file, the sliders as built (their read-back values) and
/// the ones the movie has moved since, with their new values.
pub struct HeadOf<'a> {
    pub config: &'a MorphConfig,
    pub race: i32,
    pub gender: i32,
    pub preset: &'a [u8],
    pub sliders: &'a [Slider],
    pub moved: &'a [(u8, f32)],
}

/// Whether the head has a beard: the Beard slider's entry, as the movie moved it or as read back.
pub fn bearded(head: &HeadOf) -> bool {
    let rg = race_gender(head.race, head.gender);
    let beard = head
        .moved
        .iter()
        .find(|(id, _)| *id == 0x2A)
        .map(|(_, v)| *v)
        .or_else(|| head.sliders.iter().find(|s| s.id == 0x2A).map(|s| s.stored));
    beard.is_some_and(|b| !entry_of(head.config, "beards", rg, b).is_empty())
}

/// The .mor the made head is written over (core's morph::Write takes any of the game's: they share one set of
/// templates): character creation's own base head, face.erf's.
const HEAD_FILE_BASE: &str = "hm_pcc_b01.mor";

/// The name the engine gives the hero's head when it writes it as a morph file into the hero (0x00803000: the paper
/// creature's head written by GraphicsStructures::Morph, 0x0056FA20, as "Head_Morph", its bytes put in the player
/// character's SavegamePlayerMorph, 16950; which of creation's steps calls it is not read), as a save of the original
/// holds it.
const HERO_MORPH_NAME: &str = "Head_Morph";

/// The head the editor makes (CommandCreateMorph's copy of it, 0x00809980), composed by core, and the same head as the
/// morph file the engine keeps in the hero and its saves.
pub fn compose(install: &Index, head: &HeadOf) -> Result<(Morph, Vec<u8>), String> {
    let rg = race_gender(head.race, head.gender);
    let male = head.gender != 2;
    let config = head.config;
    let mut p = HeadPreset::parse(head.preset).map_err(|e| e.to_string())?;
    let moved = |id: u8| head.moved.iter().find(|(i, _)| *i == id).map(|(_, v)| *v);
    let first = |id: u8| head.sliders.iter().find(|s| s.id == id);
    let bearded = bearded(head);
    // The value a slider stands at (the editor's): the movie's made the editor's, else the one read back.
    let stored = |id: u8| -> Option<f32> {
        if bearded && BEARD_ZEROED.contains(&id) {
            return Some(weight(rg, id, 0.0));
        }
        match moved(id) {
            Some(v) if is_weight(id) => Some(weight(rg, id, v)),
            Some(v) => Some(v),
            None => first(id).map(|s| s.stored),
        }
    };
    let entry = |kind: &str, at: f32| entry_of(config, kind, rg, at);
    // The sliders' own targets out (0x0080AB30), then weighed from the values (0x00808510).
    let shapes = &EYE_SHAPES[usize::from(rg.min(5))];
    let noses = NOSE_SHAPES[usize::from(rg.min(5))];
    for (_, negative, positive) in &PAIRS {
        for name in negative.iter().chain(positive.iter()) {
            p.set_model(name, 0.0);
        }
    }
    for (face, lashes, _) in shapes {
        p.set_model(face, 0.0);
        p.set_model(lashes, 0.0);
    }
    for (face, _) in noses {
        p.set_model(face, 0.0);
    }
    for (id, negative, positive) in &PAIRS {
        let Some(w) = stored(*id) else { continue };
        for name in *negative {
            p.set_model(name, (-w).max(0.0));
        }
        for name in *positive {
            p.set_model(name, w.max(0.0));
        }
    }
    let shape = stored(0xA).unwrap_or(0.0).round() as usize;
    if let Some((face, lashes, w)) = shape.checked_sub(1).and_then(|i| shapes.get(i)) {
        p.set_model(face, *w);
        p.set_model(lashes, *w);
    }
    let nose = stored(0x1E).unwrap_or(0.0).round() as usize;
    if let Some((face, w)) = nose.checked_sub(1).and_then(|i| noses.get(i)) {
        p.set_model(face, *w);
    }
    // The list sliders the movie moved, by their setters (DAOLib dev/CHARGEN.md, "Choices and colours").
    let face = "FaceM1";
    let hair_weights = "g_vFacialHairWeights";
    let mask = "mml_vTintMaskColours";
    let mut beard = first(0x2A).map_or(String::new(), |s| entry("beards", s.stored));
    for &(id, v) in head.moved {
        match id {
            // The hair: its model into part 2, and its cut c (not 0) as HairM1's g_vFacialHairWeights component c + 3, the
            // old hair's set back to 0.
            0x29 => {
                p.set_part(2, &entry("hairs", v));
                let cut = |at: f32| entry("hair_cuts", at).parse::<i32>().unwrap_or(0);
                if let Some(old) = first(0x29).map(|s| cut(s.stored)).filter(|c| *c != 0) {
                    p.set_value("HairM1", hair_weights, old + 3, 0.0);
                }
                let new = cut(v);
                if new != 0 {
                    p.set_value("HairM1", hair_weights, new + 3, 1.0);
                }
            }
            0x2A => {
                beard = entry("beards", v);
                p.set_part(3, &beard);
            }
            0x2B => {
                p.set_tint(3, &entry("hair_colors", v));
                p.set_tint(11, &entry("crew_cut_colors", v));
            }
            // The eyebrows: component n of FaceM1's g_vFacialHairWeights, the others of 0 to 3 cleared; -1 none.
            0x25 => {
                for c in 0..4 {
                    p.set_value(face, hair_weights, c, if c == v.round() as i32 { 1.0 } else { 0.0 });
                }
            }
            // The stubble: components 4 to 7 by the value's bits 0 to 3.
            0x26 => {
                let bits = v.round() as i32;
                for b in 0..4 {
                    p.set_value(face, hair_weights, 4 + b, if bits & (1 << b) != 0 { 1.0 } else { 0.0 });
                }
            }
            0x27 => p.set_tint(10, &entry("brow_stubble_colors", v)),
            7 => p.set_tint(2, &entry("eyes_colors", v)),
            // The skin: the diffuse texture, and the normal map of the same name with its last letter made `n`.
            0x2C => {
                let skin = entry("skins", v);
                let bare = skin.rsplit_once('.').map_or(skin.as_str(), |(b, _)| b);
                p.set_texture(face, "mml_tDiffuse", bare);
                if let Some(stem) = bare.get(..bare.len().saturating_sub(1)) {
                    p.set_texture(face, "mml_tNormalMap", &format!("{stem}n"));
                }
            }
            0x2D => p.set_tint(0, &entry("skin_colors", v)),
            // The make-up: a colour into its tint slot and its intensity into its component of mml_vTintMaskColours (0
            // where the colour is none); an intensity into its component.
            8 | 0x2E | 0x30 => {
                let (kind, slot, component, intensity) = match id {
                    8 => ("eyes_makeup_colors", 4, 1, 9),
                    0x2E => ("blush_makeup_colors", 5, 2, 0x2F),
                    _ => ("lip_makeup_colors", 1, 0, 0x31),
                };
                let colour = entry(kind, v);
                p.set_tint(slot, &colour);
                let strength = if colour.is_empty() {
                    0.0
                } else {
                    stored(intensity).unwrap_or(1.0)
                };
                p.set_value(face, mask, component, strength);
            }
            9 => p.set_value(face, mask, 1, v),
            0x2F => p.set_value(face, mask, 2, v),
            0x31 => p.set_value(face, mask, 0, v),
            _ => {}
        }
    }
    // A beard takes the jaw and chin shapes out (0x00809980).
    if !beard.is_empty() {
        for name in BEARDLESS {
            p.set_model(name, 0.0);
        }
    }
    // A man has no make-up; a woman no beard; a woman or an elf no stubble (0x00809980's setters on its copy).
    if male {
        for (kind, slot, component) in [
            ("blush_makeup_colors", 5, 2),
            ("eyes_makeup_colors", 4, 1),
            ("lip_makeup_colors", 1, 0),
        ] {
            let colour = entry(kind, 0.0);
            p.set_tint(slot, &colour);
            if colour.is_empty() {
                p.set_value(face, mask, component, 0.0);
            }
        }
    } else {
        p.set_part(3, &entry("beards", 0.0));
    }
    if !male || head.race == 2 {
        for b in 0..4 {
            p.set_value(face, hair_weights, 4 + b, 0.0);
        }
    }
    let base = install
        .read(HEAD_FILE_BASE)
        .map_err(|e| format!("{HEAD_FILE_BASE}: {e}"))?;
    p.compose_file(install, &base, HERO_MORPH_NAME)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> MorphConfig {
        let names = |n: usize| (0..n).map(|i| format!("e{i}")).collect::<Vec<_>>();
        let mut lists = Vec::new();
        for rg in 0..6u8 {
            lists.push(("heads".to_owned(), Some(rg), names(9)));
            lists.push(("hairs".to_owned(), Some(rg), names(19)));
            let beards = if rg == 0 || rg == 2 { 7 } else { 1 };
            lists.push(("beards".to_owned(), Some(rg), names(beards)));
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
        MorphConfig { lists }
    }

    /// The counts the game showed (Eluvian, 2026-10-22): 51 sliders for a human male, 55 for a female, 49 for an elf male
    /// (no beard, no stubble), the labels that pair with them.
    #[test]
    fn the_sets_by_race_and_gender() {
        let label = |id: u32| id.to_string();
        let c = config();
        let human_male = sliders(&c, 3, 1, None, &[], 0, &label);
        assert_eq!(human_male.len(), 51);
        assert_eq!(human_male[7].name, "374705"); // Beard
        assert_eq!(human_male[8].name, "374706"); // Hair / Beard Color
        assert!((human_male[3].max - 8.001).abs() < 1e-5);
        assert_eq!(sliders(&c, 3, 2, None, &[], 0, &label).len(), 55);
        let elf = sliders(&c, 2, 1, None, &[], 0, &label);
        assert_eq!(elf.len(), 49);
        assert_eq!(elf[7].name, "374707"); // Hair Color
        assert_eq!(elf[9].name, "374711"); // Eyebrow Color
        assert_eq!(sliders(&c, 1, 1, None, &[], 0, &label).len(), 51);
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
}
