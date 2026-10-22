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
//! A slider's first value is the hero's head preset's where the preset says it (its parts, tint files, skin texture and
//! facial hair weights, found in the config's lists: inferred, the engine's editor reads them back from the head at
//! 0x00808040 and kin, not read); the morph weights and the eye and nose shapes are not read from it and start at 0. A
//! slider moved keeps its value (the movie's SetValue) but does not change the head yet.

use daolib_sys::{Morph, MorphConfig};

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
    pub value: f32,
    pub min: f32,
    pub max: f32,
    pub integral: bool,
}

/// What the page reads: the groups' names and the sliders for the hero's race and gender.
#[derive(Clone, Debug, Default)]
pub struct AppearanceView {
    pub groups: Vec<String>,
    pub sliders: Vec<Slider>,
}

/// A path below `GUICharGen`.
pub fn get(view: &AppearanceView, rest: &[&str]) -> Option<String> {
    match rest {
        ["AppearanceSliderGroups", n, field] => {
            let name = view.groups.get(n.parse::<usize>().ok()?)?;
            match *field {
                "Name" => Some(name.clone()),
                "Enabled" => Some("1".into()),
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
fn race_gender(race: i32, gender: i32) -> u8 {
    let female = u8::from(gender == 2);
    match race {
        1 => 2 + female,
        2 => 4 + female,
        _ => female,
    }
}

/// The first head preset a race and gender is offered (the config's first `heads` entry: `HM_CPS_P01.mop`).
pub fn first_preset(config: &MorphConfig, race: i32, gender: i32) -> Option<String> {
    config.list("heads", race_gender(race, gender)).first().cloned()
}

/// The sliders the engine builds for a race and gender (0x0080ADA0), their first values from the head preset composed.
pub fn sliders(
    config: &MorphConfig,
    race: i32,
    gender: i32,
    preset: Option<&Morph>,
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
    for s in &mut out {
        s.value = first_value(config, rg, s.id, preset);
    }
    out
}

/// A slider's first value: the head preset's where it says it, else the game's first value (the portrait's distance 0.6,
/// a tattoo's intensity 1, the backdrop 0) or 0. Inferred: the getters (0x0080ADA0's, on the head and the paper creature's
/// portrait settings) are not read; these are the values the game showed for a new hero.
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
            .sum::<f32>(),
        0x24 => 1.0,
        0x34 => 0.6,
        _ => 0.0,
    }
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
        let human_male = sliders(&c, 3, 1, None, &label);
        assert_eq!(human_male.len(), 51);
        assert_eq!(human_male[7].name, "374705"); // Beard
        assert_eq!(human_male[8].name, "374706"); // Hair / Beard Color
        assert!((human_male[3].max - 8.001).abs() < 1e-5);
        assert_eq!(sliders(&c, 3, 2, None, &label).len(), 55);
        let elf = sliders(&c, 2, 1, None, &label);
        assert_eq!(elf.len(), 49);
        assert_eq!(elf[7].name, "374707"); // Hair Color
        assert_eq!(elf[9].name, "374711"); // Eyebrow Color
        assert_eq!(sliders(&c, 1, 1, None, &label).len(), 51);
    }
}
