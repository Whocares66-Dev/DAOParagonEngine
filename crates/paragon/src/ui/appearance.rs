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
//!   the first values read back from the preset as 0x00805F20 does (below).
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
//! A pair slider's value read back is one target's weight less its pair's (0x00805F20 at 0x00805F69 on: the positive target's
//! less the negative's); the slider setters 0x00809980 calls with a beard (0 into the mouth, cheek, chin and jaw sliders)
//! only store the slider (SetMouthHeight 0x00803300: the weight into +0x1F8 and a queued update), the targets having been
//! written by ApplySliderValues (0x00808510) before. Left: the tattoos (0x22 to 0x24: their list is the paperdoll's +0x2C4 vector, which 0x00805F20 walks), the head swapped alone on the
//! figure (the engine's ApplyMorph keeps the figure and its animation; here the figure is made again).

use daolib_sys::{HeadPreset, Index, Morph, MorphConfig};

pub use paragon_core::panels::appearance::*;

/// `GetPortraitExpressionMax` (0x007FDC90) returns this constant.
const EXPRESSION_MAX: f32 = 0.133_333_34;
const TATTOO_MASK: &str = "mml_tTattooMask";
const TATTOO_PARAMETERS: &str = "mml_vTattooParameters";

/// The head preset a race and gender is offered at a value of the Preset slider (the config's `heads`, the first
/// `HM_CPS_P01.mop`; core's [`load_head_preset`], 0x0080AC50, takes the entry at the slider's value cut to a whole number,
/// none past the list's end or below 0). The slider's setter is `SetHeadPreset` (0x0080AD80:
/// `LoadHeadPreset(value, true, true)`), its getter `GetHeadPreset` (0x007FDBF0: the value at +0x298); the file is taken as
/// `LoadHeadPresetByName` (0x0080AB80) does: found by name, and used only if it is a `GFF V4.0` file of more than 0x1C
/// bytes (core's [`load_head_preset_by_name`]; any other leaves no preset).
pub fn preset(config: &MorphConfig, race: i32, gender: i32, at: f32) -> Option<String> {
    let name = load_head_preset(at, config.list("heads", race_gender(race, gender)));
    (!name.is_empty()).then(|| name.to_owned())
}

/// The sliders the engine builds for a race and gender (0x0080ADA0), their first values read back from the head preset
/// (`preset` composed, `models` its targets; 0x00805F20) at value `at` of the Preset slider (+0x298, which its getter
/// `GetHeadPreset` 0x007FDBF0 returns as kept).
pub fn sliders(
    config: &MorphConfig,
    race: i32,
    gender: i32,
    background: i32,
    preset: Option<&Morph>,
    models: &[(String, f32)],
    at: f32,
    name: &dyn Fn(u32) -> String,
) -> Vec<Slider> {
    let rg = race_gender(race, gender);
    // `GetGender() == 1` (0x007FDCA0's test).
    let male = gender == 1;
    // A beard where the race and gender's beards list is not empty (0x0080ADA0: the list's count tested for 0, then the
    // slider's top its count less one); the stubble for a male not an elf (racial type 2, 0x0080ADA0's `GetRacialType() == 2`).
    let beards = male && !config.list("beards", rg).is_empty();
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
    // +0x2C4, the double at 0x00AF0EB0); that list is the hero's own, by race and background (BuildTattooList 0x00804390,
    // core's `tattoo_list`: the game's 8.001 for a human's nine, 16.001 for a Dalish elf's seventeen).
    let tattoo_list = tattoo_list(race, background, config.list("tattoos", rg));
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
            s.stored = first_value(config, rg, s.id, preset, &tattoo_list);
            s.value = s.stored;
        }
    }
    out
}

/// A list slider's first value: the head preset's where it says it, as 0x00805F20 reads them back (an entry's place in its
/// list), else the game's first value (a tattoo's intensity 1) or 0. The portrait sliders' (0x32 to 0x39) are the paper
/// creature's portrait record's, given by the caller (`portrait::paper_default`).
fn first_value(config: &MorphConfig, rg: u8, id: u8, preset: Option<&Morph>, tattoos: &[TattooEntry]) -> f32 {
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
        0x23 => place("tattoo_colors", tint(6)),
        // The tattoo's place in the hero's list: FaceM1's `mml_tTattooMask` texture and the first of
        // `mml_vTattooParameters`' components 0 to 3 above 1e-6, matched against the list's mask and component (0x00805F20;
        // 0 where none matches).
        0x22 => {
            let bare = |n: &str| n.rsplit_once('.').map_or(n, |(b, _)| b).to_ascii_lowercase();
            let mask = face
                .and_then(|(_, p)| p.textures.iter().find(|(n, _)| n.eq_ignore_ascii_case(TATTOO_MASK)))
                .map(|(_, t)| bare(t))
                .unwrap_or_default();
            let comp = (0..4).find(|c| component(TATTOO_PARAMETERS, *c) > 1e-6);
            comp.and_then(|c| {
                tattoos
                    .iter()
                    .position(|e| !mask.is_empty() && bare(&e.mask) == mask && e.component == c as i32)
            })
            .map_or(0.0, |p| p as f32)
        }
        0x24 => 1.0,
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
    pub background: i32,
    pub preset: &'a [u8],
    /// What the preset's load adds to the recipe ([`loaded_edits`]).
    pub loaded: &'a [Edit],
    pub sliders: &'a [Slider],
    pub moved: &'a [(u8, f32)],
}

/// Whether the head has a beard: the Beard slider's entry, as the movie moved it or as read back. This is `CharGenUpdateBeardMessage`'s
/// rule (0x00737050: the beard slider above its threshold switches the Mouth and Jaw / Cheeks groups off, below it on), kept as state
/// read by the groups' `Enabled` (`AppearanceView::beard`) rather than as a message.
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

/// One thing the editor's reset and a preset's load put in the recipe that the preset file may not say (applied to a
/// parsed preset).
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    Tint(u32, String),
    Value(&'static str, &'static str, i32, f32),
    Texture(&'static str, &'static str, String),
}

impl Edit {
    pub fn apply(&self, p: &mut HeadPreset) {
        match self {
            Self::Tint(slot, name) => p.set_tint(*slot, name),
            Self::Value(node, parameter, index, value) => p.set_value(node, parameter, *index, *value),
            Self::Texture(node, parameter, name) => p.set_texture(node, parameter, name),
        }
    }
}

/// What the editor's reset (0x00808040) and the preset's load (`LoadHeadPresetFile`, 0x00809F50) leave in the recipe beyond
/// the file: the reset writes first and the file takes over where it has a value, so each is added only where the file has
/// none (read from what the file alone composes), then the load's race rule is applied last.
/// - FaceM1's `mml_vTattooParameters` vectors 1 to 4 are (1, 1, 1, 1) (0x00802AB0) and `g_vFacialHairColour`'s vector 0
///   (0.08, 0.04, 0.05, 1) (0x00802AB0, constants 0x00B26070, 0x00B26074, 0x00AF88AC);
/// - the tattoo colour is the list's first (`SetTattooColor(0)`, 0x00804F60: tint slots 6 to 9; the shipped list's first is
///   `T1_TAT_BLK`);
/// - a Dalish elf and a dwarf commoner wear the first tattoo (`SetTattoo(1.0)`, 0x008039B0, with the intensity the reset
///   gave, 1: the old entry's component set to 0, the mask in, its component 1).
pub fn loaded_edits(
    install: &Index,
    preset: &[u8],
    race: i32,
    gender: i32,
    background: i32,
    config: &MorphConfig,
) -> Vec<Edit> {
    let rg = race_gender(race, gender);
    let mut edits = Vec::new();
    let made = HeadPreset::parse(preset).and_then(|p| p.compose(install)).ok();
    let face = made
        .as_ref()
        .and_then(|m| m.parameters.iter().find(|(n, _)| n.eq_ignore_ascii_case("FaceM1")));
    let vectors = |parameter: &str| {
        face.and_then(|(_, p)| p.vectors.iter().find(|(n, _)| n.eq_ignore_ascii_case(parameter)))
            .map_or(0, |(_, v)| v.len())
    };
    for k in 1..=4usize {
        if vectors(TATTOO_PARAMETERS) <= k {
            for c in 0..4 {
                edits.push(Edit::Value("FaceM1", TATTOO_PARAMETERS, (4 * k + c) as i32, 1.0));
            }
        }
    }
    if vectors("g_vFacialHairColour") == 0 {
        for (c, v) in [0.08, 0.04, 0.05, 1.0].into_iter().enumerate() {
            edits.push(Edit::Value("FaceM1", "g_vFacialHairColour", c as i32, v));
        }
    }
    let colour = config.list("tattoo_colors", rg).first().cloned().unwrap_or_default();
    for slot in TATTOO_TINT_SLOTS {
        let has = made
            .as_ref()
            .and_then(|m| m.tints.get(slot as usize))
            .is_some_and(|t| !t.is_empty());
        if !has {
            edits.push(Edit::Tint(slot, colour.clone()));
        }
    }
    let tattoos = tattoo_list(race, background, config.list("tattoos", rg));
    if default_tattoo(race, background) && tattoos.len() > 1 {
        edits.push(Edit::Value("FaceM1", TATTOO_PARAMETERS, tattoos[0].component, 0.0));
        edits.push(Edit::Texture("FaceM1", TATTOO_MASK, tattoos[1].mask.clone()));
        edits.push(Edit::Value("FaceM1", TATTOO_PARAMETERS, tattoos[1].component, 1.0));
    }
    edits
}

/// The .mor the made head is written over (core's morph::Write takes any of the game's: they share one set of
/// templates): character creation's own base head, face.erf's.
const HEAD_FILE_BASE: &str = "hm_pcc_b01.mor";

/// The name the engine gives the hero's head when it writes it as a morph file into the hero (0x00803000: the paper
/// creature's head written by GraphicsStructures::Morph, 0x0056FA20, as "Head_Morph", its bytes put in the player
/// character's SavegamePlayerMorph, 16950, as the appearance and voice page is left, 0x00736EDA), as a save of the
/// original holds it.
const HERO_MORPH_NAME: &str = "Head_Morph";

/// The weight a beard's excluded target must exceed, either way, to be taken out (`BuildMorphRecipe` 0x00809980 at 0x00809C1E: the
/// float 0.001 compared with `GetMorphTargetWeight`).
const BEARD_TARGET_THRESHOLD: f32 = 0.001;

/// What each make-up colour setter writes: its colour list, the tint slot, the `mml_vTintMaskColours` component and the slider
/// whose stored intensity goes into it: `SetBlushColor` 0x00805AE0 (tint 5, component 2 at 0x00805B4B, intensity slider 0x2F, the
/// float at +0x2B4), `SetEyeShadowColor` (tint 4, component 1, slider 9, +0x21C) and `SetLipColor` 0x00805D00 (tint 1, component
/// 0, slider 0x31, +0x2BC). The slider ids are the ones `GUIPaperdoll::BuildSliderEntries` 0x0080ADA0 makes (0x2F blush, 9 eye shadow, 0x31 lip).
const MAKEUP_SETTERS: [(&str, u32, i32, u8); 3] = [
    ("blush_makeup_colors", 5, 2, 0x2F),
    ("eyes_makeup_colors", 4, 1, 9),
    ("lip_makeup_colors", 1, 0, 0x31),
];

/// Whether a beard takes an excluded target out of the head, by the weight it holds (`BuildMorphRecipe` 0x00809980, 0x00809C1E).
fn beard_takes_out(held: f32) -> bool {
    held.abs() > BEARD_TARGET_THRESHOLD
}

/// A make-up colour's mask component: the intensity the editor holds when the tint is not empty, else 0 (`SetBlushColor`
/// 0x00805AE0 at 0x00805B4B, `SetEyeShadowColor`, `SetLipColor` 0x00805D00).
fn makeup_strength(colour: &str, intensity: Option<f32>) -> f32 {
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
fn slider_base_weight(held_base: f32, old_target: f32, weight: f32) -> f32 {
    held_base + old_target - weight
}

/// One slider target set as SetSliderTargetWeight (0x00807F10) sets it, with keep false (0x00807F94 tests it): the mesh's
/// base target (UH_UEM_BASa_0 for a UEM_ target, UH_ULM_BASa_0 for ULM_, else UH_UHM_BASa_0: the mesh argument 1, 2, 0 of
/// 0x00807F9D to 0x00807FE1) takes the target's old weight back (the add at 0x00807FC6), then minus the new weight
/// (the add at 0x00808001), and the target is set (0x00808024).
fn slider_target(p: &mut HeadPreset, name: &str, weight: f32) {
    let base = match name.get(..4) {
        Some(m) if m.eq_ignore_ascii_case("UEM_") => "UH_UEM_BASa_0",
        Some(m) if m.eq_ignore_ascii_case("ULM_") => "UH_ULM_BASa_0",
        _ => "UH_UHM_BASa_0",
    };
    let weight_of = |p: &mut HeadPreset, name: &str| {
        p.models()
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map_or(0.0, |(_, w)| *w)
    };
    let old = weight_of(p, name);
    let held = weight_of(p, base);
    p.set_model(base, slider_base_weight(held, old, weight));
    p.set_model(name, weight);
}

/// The head the editor makes (CommandCreateMorph's copy of it, 0x00809980), composed by core, and the same head as the
/// morph file the engine keeps in the hero and its saves.
pub fn compose(install: &Index, head: &HeadOf) -> Result<(Morph, Vec<u8>), String> {
    let rg = race_gender(head.race, head.gender);
    let male = head.gender == 1;
    let config = head.config;
    let mut p = HeadPreset::parse(head.preset).map_err(|e| e.to_string())?;
    for edit in head.loaded {
        edit.apply(&mut p);
    }
    let tattoos = tattoo_list(head.race, head.background, config.list("tattoos", rg));
    let moved = |id: u8| head.moved.iter().find(|(i, _)| *i == id).map(|(_, v)| *v);
    let first = |id: u8| head.sliders.iter().find(|s| s.id == id);
    // The value a slider stands at (the editor's): the movie's made the editor's, else the one read back. A beard's zeroing of
    // the thirteen mouth, cheek, chin and jaw sliders comes after the head's sliders are applied (`BuildMorphRecipe` 0x00809980:
    // `ApplySliderValues` at 0x00809A4A first, the setters at 0x00809B1D onward store the zero in the slider and queue an update,
    // not rewriting the targets), so the head is composed from the values the sliders stand at, and only the eighteen targets
    // below are taken out of it.
    let stored = |id: u8| -> Option<f32> {
        match moved(id) {
            Some(v) if is_weight(id) => Some(weight(rg, id, v)),
            Some(v) => Some(v),
            None => first(id).map(|s| s.stored),
        }
    };
    let entry = |kind: &str, at: f32| entry_of(config, kind, rg, at);
    // The sliders' own targets out (0x0080AB30), then weighed from the values (0x00808510), each through
    // SetSliderTargetWeight (0x00807F10), which keeps the mesh's base target at minus the sum of the targets.
    let shapes = &EYE_SHAPES[usize::from(rg.min(5))];
    let noses = NOSE_SHAPES[usize::from(rg.min(5))];
    for (_, negative, positive) in &PAIRS {
        for name in negative.iter().chain(positive.iter()) {
            slider_target(&mut p, name, 0.0);
        }
    }
    for (face, lashes, _) in shapes {
        slider_target(&mut p, face, 0.0);
        slider_target(&mut p, lashes, 0.0);
    }
    for (face, _) in noses {
        slider_target(&mut p, face, 0.0);
    }
    for (id, negative, positive) in &PAIRS {
        let Some(w) = stored(*id) else { continue };
        for name in *negative {
            slider_target(&mut p, name, (-w).max(0.0));
        }
        for name in *positive {
            slider_target(&mut p, name, w.max(0.0));
        }
    }
    // The shape indices are the stored floats truncated toward zero (FISTP under a truncating control word, 0x00808CE3, 0x0080974C).
    let shape = stored(0xA).unwrap_or(0.0).trunc() as usize;
    if let Some((face, lashes, w)) = shape.checked_sub(1).and_then(|i| shapes.get(i)) {
        slider_target(&mut p, face, *w);
        slider_target(&mut p, lashes, *w);
    }
    let nose = stored(0x1E).unwrap_or(0.0).trunc() as usize;
    if let Some((face, w)) = nose.checked_sub(1).and_then(|i| noses.get(i)) {
        slider_target(&mut p, face, *w);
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
                p.set_value(face, mask, component, makeup_strength(&colour, stored(intensity)));
            }
            9 => p.set_value(face, mask, 1, v),
            0x2F => p.set_value(face, mask, 2, v),
            0x31 => p.set_value(face, mask, 0, v),
            // The tattoo colour: its entry of `tattoo_colors` into four tint slots (SetTattooColor 0x00804F60).
            0x23 => {
                for slot in TATTOO_TINT_SLOTS {
                    p.set_tint(slot, &entry("tattoo_colors", v));
                }
            }
            _ => {}
        }
    }
    // The tattoo (SetTattoo 0x008039B0, SetTattooIntensity 0x00803C80): the old one's component back to 0, the new one's
    // mask in, and where it has a mask its component takes the intensity; an intensity alone goes to the standing tattoo's
    // component, from the first above 0.
    if moved(0x22).is_some() || moved(0x24).is_some() {
        let at = |v: f32| {
            tattoos
                .get(v.round().max(0.0) as usize)
                .cloned()
                .unwrap_or(TattooEntry {
                    mask: String::new(),
                    component: 0,
                })
        };
        let was = first(0x22).map_or(0.0, |s| s.stored);
        let now = moved(0x22).unwrap_or(was);
        let intensity = moved(0x24).or_else(|| first(0x24).map(|s| s.stored)).unwrap_or(1.0);
        let tattoo = at(now);
        if moved(0x22).is_some() {
            p.set_value(face, TATTOO_PARAMETERS, at(was).component, 0.0);
            p.set_texture(face, TATTOO_MASK, &tattoo.mask);
        }
        let intensity_goes = if moved(0x22).is_some() {
            !tattoo.mask.is_empty()
        } else {
            now >= 1e-6
        };
        if intensity_goes {
            p.set_value(face, TATTOO_PARAMETERS, tattoo.component, intensity);
        }
    }
    // A beard takes the jaw and chin shapes out (0x00809980): each target the head holds above 0.001 either way (0x00809C1E) is
    // set to 0 through `SetSliderTargetWeight` with keep false (0x00809C52), which gives its old weight back to its mesh's base
    // target ([`slider_target`]).
    if !beard.is_empty() {
        for name in BEARDLESS {
            let held = p
                .models()
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(name))
                .map_or(0.0, |(_, w)| *w);
            if beard_takes_out(held) {
                slider_target(&mut p, name, 0.0);
            }
        }
    }
    // A man has no make-up; a woman no beard; a woman or an elf no stubble (0x00809980's setters on its copy: for a man the
    // colour setters at 0x00809C8A write the intensity the editor holds where the tint is not empty, else 0).
    if male {
        for (kind, slot, component, intensity) in MAKEUP_SETTERS {
            let colour = entry(kind, 0.0);
            p.set_tint(slot, &colour);
            // `SetBlushColor` 0x00805AE0, `SetEyeShadowColor` and `SetLipColor` 0x00805D00 (0x00805B4B, 0x00805D5D): the mask's
            // component is the intensity the editor holds when the tint is not empty, else 0.
            p.set_value(face, mask, component, makeup_strength(&colour, stored(intensity)));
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

    fn config() -> MorphConfig {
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
        MorphConfig { lists }
    }

    /// The counts the game showed (Eluvian, 2026-10-22): 51 sliders for a human male, 55 for a female, 49 for an elf male
    /// (no beard, no stubble), the labels that pair with them.
    #[test]
    fn the_sets_by_race_and_gender() {
        let label = |id: u32| id.to_string();
        let c = config();
        let human_male = sliders(&c, 3, 1, 5, None, &[], 0.0, &label);
        assert_eq!(human_male.len(), 51);
        assert_eq!(human_male[7].name, "374705"); // Beard
        assert_eq!(human_male[8].name, "374706"); // Hair / Beard Color
        assert!((human_male[3].max - 8.001).abs() < 1e-5);
        assert_eq!(sliders(&c, 3, 2, 5, None, &[], 0.0, &label).len(), 55);
        let elf = sliders(&c, 2, 1, 3, None, &[], 0.0, &label);
        assert_eq!(elf.len(), 49);
        assert_eq!(elf[7].name, "374707"); // Hair Color
        assert_eq!(elf[9].name, "374711"); // Eyebrow Color
        assert_eq!(sliders(&c, 1, 1, 4, None, &[], 0.0, &label).len(), 51);
        // The tattoo slider runs to its list's count less 0.999: a Dalish elf's 17 entries, not the config's 9.
        let dalish = sliders(&c, 2, 1, 1, None, &[], 0.0, &label);
        assert!((dalish[3].max - 16.001).abs() < 1e-4);
        // The portrait expression's top: GetPortraitExpressionMax (0x007FDC90) returns 0.13333334.
        assert_eq!(dalish.last().unwrap().max, EXPRESSION_MAX);
    }

    /// `GetTattooCount` (0x007FF970) counts every entry of the hero's tattoo list, its none entry too, and the Tattoo
    /// slider (0x22) runs to that count less 0.999 (0x0080BC0F): a human's 9 give 8.001, a dwarf noble's 5 give 4.001, and
    /// a hero with nothing of their own takes 1 + 4 for each of the config's 9 masks, 37, giving 36.001.
    #[test]
    fn get_tattoo_count_counts_every_entry_of_the_list() {
        let label = |id: u32| id.to_string();
        let c = config();
        let top = |race: i32, background: i32| {
            sliders(&c, race, 1, background, None, &[], 0.0, &label)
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
        let label = |id: u32| id.to_string();
        let mut c = config();
        // What `Load` leaves of a config with no tattoos read: the list's one empty entry (0x008024B4 to 0x00802810).
        for (kind, _, names) in &mut c.lists {
            if kind == "tattoos" {
                *names = vec![String::new()];
            }
        }
        let s = sliders(&c, 1, 1, 4, None, &[], 0.0, &label);
        let tattoo = s.iter().find(|s| s.id == 0x22).unwrap();
        assert!((tattoo.max - 4.001).abs() < 1e-5);
    }

    /// `LoadHeadPreset` 0x0080AC50 keeps the slider's value as given (+0x298 at 0x0080ACA8), which `GetHeadPreset`
    /// (0x007FDBF0) reads back: the Preset slider stands at 1.7, not 2 or 1.
    #[test]
    fn load_head_preset_keeps_the_value_unrounded() {
        let label = |id: u32| id.to_string();
        let s = sliders(&config(), 3, 1, 5, None, &[], 1.7, &label);
        let p = s.iter().find(|s| s.id == 0x28).unwrap();
        assert_eq!(p.stored, 1.7);
        assert_eq!(p.value, 1.7);
    }

    /// `AddAppearanceSlider` 0x00739B10: an id with no definition built for the hero (0x0080ADA0) adds no slider (the loop
    /// runs out to 0x00739D00): no beard or stubble for a woman, no make-up for a man, neither beard nor stubble for an
    /// elf man (no beards list), and never 0x37 (added at 0x0073A43C, never built).
    #[test]
    fn add_appearance_slider_adds_no_slider_for_an_id_with_no_definition() {
        let label = |id: u32| id.to_string();
        let c = config();
        let has = |s: &[Slider], id: u8| s.iter().any(|s| s.id == id);
        let human_male = sliders(&c, 3, 1, 5, None, &[], 0.0, &label);
        let human_female = sliders(&c, 3, 2, 5, None, &[], 0.0, &label);
        let elf_male = sliders(&c, 2, 1, 3, None, &[], 0.0, &label);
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

    /// `AddAppearanceSlider` 0x00739B10: each defined id adds one slider at the list's end (0x00739CB1 / 0x00739CD8), so the
    /// sliders run in the caller's call order (0x00739D20), each in the group the call gives (0x00739C23).
    #[test]
    fn add_appearance_slider_appends_in_call_order_with_the_calls_group() {
        let label = |id: u32| id.to_string();
        let s = sliders(&config(), 3, 1, 5, None, &[], 0.0, &label);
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
        let label = |id: u32| id.to_string();
        let s = sliders(&config(), 3, 1, 5, None, &[], 2.0, &label);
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
        let label = |id: u32| id.to_string();
        let c = config();
        let human_male = sliders(&c, 3, 1, 5, None, &[], 0.0, &label);
        assert_eq!(human_male.iter().position(|s| s.id == 0x2A), Some(7));
        let head = |race: i32, sliders: &[Slider], moved: &[(u8, f32)]| {
            bearded(&HeadOf {
                config: &c,
                race,
                gender: 1,
                background: 5,
                preset: &[],
                loaded: &[],
                sliders,
                moved,
            })
        };
        assert!(head(3, &human_male, &[(0x2A, 2.0)]));
        let elf_male = sliders(&c, 2, 1, 3, None, &[], 0.0, &label);
        assert!(!head(2, &elf_male, &[]));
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

    /// `AddAppearanceSlider` 0x00739B10 takes the first definition with the id (the loop breaks there, 0x00739B87): each id
    /// is on the screen once.
    #[test]
    fn add_appearance_slider_adds_each_id_once() {
        let label = |id: u32| id.to_string();
        let c = config();
        for (race, gender) in [(3, 1), (3, 2), (2, 1), (1, 1)] {
            let s = sliders(&c, race, gender, 5, None, &[], 0.0, &label);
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
        assert_eq!(preset(&c, 3, 1, 1.7).as_deref(), Some("e1"));
        assert_eq!(preset(&c, 3, 1, 9.0), None);
        assert_eq!(preset(&c, 3, 1, -1.0), None);
        assert_eq!(preset(&c, 3, 1, -0.5).as_deref(), Some("e0"));
    }
}
