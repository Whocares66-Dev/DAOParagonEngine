//! Slider construction, recipe read-back, and changes written by the movie.

use std::{
    collections::HashMap,
    io::{Cursor, Write},
};

use super::super::openers::index;
use super::presets::{FACIAL_HAIR_WEIGHTS, Lists, PresetHead, material_vectors};
use super::targets::{get_nose_shape_count, read_back, shown, weight};
use super::tattoos::{RACIAL_DWARF, RACIAL_ELF, TATTOO_MASK, TATTOO_PARAMETERS, TattooEntry, tattoo_list};
use super::view::Slider;

/// The config's race and gender index (core's RaceGender) of a race (1 dwarf, 2 elf, 3 human) and a gender (1 male, 2
/// female): `GUIPaperdoll::GetRaceGenderIndex` (0x007FDCA0), for the racial type 1 dwarf 2 + female, 2 elf 4 + female,
/// any other human 0 + female, where female is any gender but 1 (`GetGender() != 1`). `GetHeroRaceGenderIndex`
/// (0x007FDCF0) is this for the paperdoll's hero (+0x58): the callers pass that creature's race and gender.
pub fn race_gender(race: i32, gender: i32) -> u8 {
    let female = u8::from(gender != 1);
    match race {
        RACIAL_DWARF => 2 + female,
        RACIAL_ELF => 4 + female,
        _ => female,
    }
}

/// The sliders a beard sets to 0 (0x00809980's setters with a beard: the mouth's, the cheeks', the chin's and the
/// jaw's).
pub(super) const BEARD_ZEROED: [u8; 13] = [0, 1, 2, 3, 0xB, 0xC, 0xD, 0xE, 0xF, 0x12, 0x13, 0x14, 0x15];

/// `GetPortraitExpressionMax` (0x007FDC90) returns this constant.
pub(super) const EXPRESSION_MAX: f32 = 0.133_333_34;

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
    // slider's top its count less one); the stubble for a male not an elf (racial type 2, 0x0080ADA0's `GetRacialType()
    // == 2`).
    let beards = male && !lists("beards").is_empty();
    let stubble = male && race != RACIAL_ELF;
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
    // The tattoo's top is the paperdoll's tattoo list's count less 0.999 (0x0080BC0F to 0x0080BC26: 0x007FF970's count
    // of +0x2C4, the double at 0x00AF0EB0); that list is the hero's own, by race and background (BuildTattooList
    // 0x00804390, core's `tattoo_list`: the game's 8.001 for a human's nine, 16.001 for a Dalish elf's seventeen).
    let tattoo_list = tattoo_list(race, background, lists("tattoos"));
    add(TATTOO_SLIDER, 374701, 1, 0.0, tattoo_list.len() as f32 - 0.999, true);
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
    // Portrait: the portrait's camera and backdrop (0x32 to 0x36, 0x38 the backdrop; 0x0080C043 to 0x0080C3E8; 0x37 is
    // added at 0x0073A43C but not built). The expression's top is what GetPortraitExpressionMax (0x007FDC90) returns, a
    // constant 0.13333334 (BuildSliderEntries calls it at 0x0080C372).
    add(0x32, 374751, 8, -30.0, 30.0, false);
    add(0x33, 374752, 8, -45.0, 45.0, false);
    add(0x34, 374753, 8, 0.5, 0.72, false);
    add(0x35, 374754, 8, -0.036, 0.036, false);
    add(0x36, 374755, 8, -0.02, 0.1, false);
    add(crate::gui::portrait::BACKGROUND_SLIDER, 374756, 8, 1.0, 20.0, true);
    // `GetPortraitExpressionMax` (0x007FDC90) returns the constant [`EXPRESSION_MAX`], which the slider's top is.
    add(0x39, 374757, 8, 0.0, EXPRESSION_MAX, false);
    let read = read_back(rg, models);
    let beard = preset.and_then(|m| m.parts.get(3)).is_some_and(|b| !b.is_empty());
    for s in &mut out {
        if beard && zero_beard_slider(s, rg) {
            continue;
        }
        if s.id == 0x28 {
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
/// 0x00B24D80, compared for the tattoo's component (0x00806FA4), the eyebrows (0x00807288) and the stubble
/// (0x0080736B).
pub(super) const RECIPE_COMPONENT_SET: f32 = 1e-6;

/// The value the eyebrows read back as where none of their components is set (the float -1.0 at 0x00AE2E00 stored at
/// 0x008071EA): no eyebrows.
pub(super) const NO_EYEBROWS: f32 = -1.0;

/// The make-up's and the tattoo's intensity where the recipe has no such component (`FLD1` stored at 0x00806335,
/// 0x00807144, 0x008078CB and 0x008079DA before the component is looked for).
pub(super) const RECIPE_INTENSITY_DEFAULT: f32 = 1.0;

/// A list slider's first value, as `GUI::GUIPaperdoll::ReadSlidersFromRecipe` (0x00805F20) reads it back from the head
/// preset's recipe; with no preset, as the editor's reset leaves it. The portrait sliders' (0x32 to 0x39) are the paper
/// creature's portrait record's, given by the caller (`portrait::paper_default`).
///
/// - A colour is its tint's place in its config list (`GetListIndex` 0x007FFB70: 0 where it is not listed): the skin's
///   tint 0 in `skin_colors` (0x008077F0), the lips' 1 in `lip_makeup_colors` (0x0080796E), the eyes' 2 in
///   `eyes_colors` (0x008062B4), the hair's 3 in `hair_colors` (0x008076B3), the eye shadow's 4 in `eyes_makeup_colors`
///   (0x008062F3), the blush's 5 in `skin_colors` too (the list at config +0x1A0 again, 0x0080785C), the tattoo's 6 in
///   `tattoo_colors` (0x008070D5) and the eyebrows' 10 in `brow_stubble_colors` (0x008073BE).
/// - The skin is FaceM1's `mml_tDiffuse` texture's place in `skins` (0x00807787), 0 with no such texture; the beard
///   part 3's place in the hero's `beards` (0x00807647).
/// - The hair is the first of the hero's `hairs` whose name is part 2 and whose cut is the one HairM1's
///   `g_vFacialHairWeights` says: 1 more than the first of its components 4 to 7 above 0 (0x008074C7), 0 for none
///   (0x00807500 to 0x00807633); 0 where none is both.
/// - The make-up's intensities are FaceM1's `mml_vTintMaskColours` components 0 lips (0x00807A18), 1 eye shadow
///   (0x0080636F) and 2 blush (0x00807909), each [`RECIPE_INTENSITY_DEFAULT`] where the recipe has none.
/// - The eyebrows are the first of FaceM1's `g_vFacialHairWeights` components 0 to 3 above [`RECIPE_COMPONENT_SET`],
///   [`NO_EYEBROWS`] for none (0x008071F4 to 0x008072C0); the stubble its components 4 to 7 above it as bits 0 to 3
///   (0x008072D0 to 0x008073B0).
/// - The tattoo, where FaceM1 has an `mml_tTattooMask` texture (0x00806ED3): the component is the first of
///   `mml_vTattooParameters`' 0 to 3 above [`RECIPE_COMPONENT_SET`], 0 for none (0x00806E9B); the value the last entry
///   of the hero's tattoo list with that mask and component (the walk at 0x00806FE0 goes on past a match), 0 for none.
///   Its intensity is that component of `mml_vTattooParameters` (0x00807185), [`RECIPE_INTENSITY_DEFAULT`] where there
///   is none.
///
/// Names are matched without case or extension, as the composed preset gives them.
fn first_value(lists: &Lists, id: u8, preset: Option<&PresetHead>, tattoos: &[TattooEntry]) -> f32 {
    fn bare(n: &str) -> &str {
        n.rsplit_once('.').map_or(n, |(b, _)| b)
    }
    // An entry's place in a list.
    let place = |kind: &str, name: &str| -> f32 {
        let name = bare(name);
        lists(kind)
            .iter()
            .position(|e| bare(e).eq_ignore_ascii_case(name))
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
    // A component of one of a node's vector parameters, the vectors laid end to end (`FindMorphMaterialParam`
    // 0x007FF760: none where the recipe has no such component).
    let component_of = |vectors: &[(String, Vec<[f32; 4]>)], parameter: &str, at: usize| -> Option<f32> {
        material_vectors(vectors, parameter)?.get(at / 4).map(|v| v[at % 4])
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
                .find(|c| hair(FACIAL_HAIR_WEIGHTS, 4 + c).is_some_and(|v| v > 0.0))
                .map_or(0, |c| c + 1);
            let name = bare(part(2));
            let cuts = lists("hair_cuts");
            let cut_of = |i: usize| cuts.get(i).and_then(|c| index(c)).unwrap_or(0);
            (0..lists("hairs").len())
                .find(|&i| bare(&lists("hairs")[i]).eq_ignore_ascii_case(name) && cut_of(i) == cut)
                .map_or(0.0, |p| p as f32)
        }
        0x2A => place("beards", part(3)),
        0x31 => face("mml_vTintMaskColours", 0).unwrap_or(RECIPE_INTENSITY_DEFAULT),
        9 => face("mml_vTintMaskColours", 1).unwrap_or(RECIPE_INTENSITY_DEFAULT),
        0x2F => face("mml_vTintMaskColours", 2).unwrap_or(RECIPE_INTENSITY_DEFAULT),
        0x25 => (0..4)
            .find(|c| set(face(FACIAL_HAIR_WEIGHTS, *c)))
            .map_or(NO_EYEBROWS, |c| c as f32),
        0x26 => (0..4)
            .filter(|b| set(face(FACIAL_HAIR_WEIGHTS, 4 + b)))
            .fold(0u32, |bits, b| bits | 1 << b) as f32,
        0x23 => place("tattoo_colors", tint(6)),
        TATTOO_SLIDER => texture(TATTOO_MASK).map_or(0.0, |mask| {
            let mask = bare(mask);
            let c = tattoo_component() as i32;
            tattoos
                .iter()
                .rposition(|e| bare(&e.mask).eq_ignore_ascii_case(mask) && e.component == c)
                .map_or(0.0, |p| p as f32)
        }),
        0x24 => face(TATTOO_PARAMETERS, tattoo_component()).unwrap_or(RECIPE_INTENSITY_DEFAULT),
        _ => 0.0,
    }
}

const SLIDER_PATH_PREFIX: &str = "GUICharGen.AppearanceSliders.";
const SLIDER_PATH_SUFFIX: &str = ".Value";
const SLIDER_PATH_CAPACITY: usize =
    SLIDER_PATH_PREFIX.len() + usize::MAX.ilog10() as usize + 1 + SLIDER_PATH_SUFFIX.len();

/// The canonical key fits on the stack for every slider index.
fn write_slider_value_path(at: usize, buffer: &mut [u8; SLIDER_PATH_CAPACITY]) -> &str {
    let mut path = Cursor::new(buffer.as_mut_slice());
    write!(path, "{SLIDER_PATH_PREFIX}{at}{SLIDER_PATH_SUFFIX}").expect("slider path fits");
    let len = path.position() as usize;
    std::str::from_utf8(&path.into_inner()[..len]).expect("slider path is ASCII")
}

/// Tree path of appearance slider `at`'s written value: where the movie writes a slider it moves
/// (AppearanceSoundSetScene.as `MakeSliderChangedFunc`, `SetValue <attribute>.Value`).
pub fn slider_value_path(at: usize) -> String {
    write_slider_value_path(at, &mut [0; SLIDER_PATH_CAPACITY]).to_owned()
}

fn zero_beard_slider(slider: &mut Slider, rg: u8) -> bool {
    if !BEARD_ZEROED.contains(&slider.id) {
        return false;
    }
    slider.stored = weight(rg, slider.id, 0.0);
    slider.value = 0.0;
    true
}

/// The sliders the movie has moved, with their values: those whose written value
/// (`GUICharGen.AppearanceSliders.<n>.Value`) differs from the one they were built with.
pub fn moved(sliders: &[Slider], written: &HashMap<String, String>) -> Vec<(u8, f32)> {
    if written.is_empty() {
        return Vec::new();
    }
    let mut path = [0; SLIDER_PATH_CAPACITY];
    sliders
        .iter()
        .enumerate()
        .filter_map(|(at, s)| {
            let v = written
                .get(write_slider_value_path(at, &mut path))?
                .parse::<f32>()
                .ok()?;
            ((v - s.value).abs() > 1e-4).then_some((s.id, v))
        })
        .collect()
}

/// `GUI::GUIPaperdoll::CommandCreateMorph::Execute` (0x007C11D0): what the head's build leaves of the editor, and the
/// moved sliders the head then stands made from. The command builds the recipe (`BuildMorphRecipe` 0x00809980 at
/// 0x007C130E) with the paperdoll's building byte (+0xD8) set before it (0x007C12F5) and cleared after it (0x007C1316),
/// and `QueueMorphUpdate` (0x00802BF0) queues nothing while that byte is set (0x00802BF7). So the setters the build
/// calls with a `beard` (0 into each of [`BEARD_ZEROED`], `SetMouthHeight` 0x00803300 and the like: the weight of 0
/// kept, the movie shown 0) change the editor without asking for another head: the head just built stays until a slider
/// is moved again. The list given back is [`moved`] after those setters, which the host keeps as what its head is made
/// from.
///
/// Left to the host, which composes on the spot where the exe hands a task to a thread: the request and the task made
/// and queued (0x007C1286 to 0x007C133A), the started byte (+0x4) and the hand-over of the composed head once the
/// request is done (0x007C1218 to 0x007C1243), and the dropping of a command whose figure (+0x14 against the
/// paperdoll's +0x58) or generation (+0x8 against +0x2F0) is no longer the paperdoll's (0x007C11FA to 0x007C1374): with
/// no queue no command outlives the state it was made for.
pub fn command_create_morph_execute(
    sliders: &mut [Slider],
    written: &mut HashMap<String, String>,
    rg: u8,
    beard: bool,
) -> Vec<(u8, f32)> {
    if beard {
        let mut path = [0; SLIDER_PATH_CAPACITY];
        for (at, s) in sliders.iter_mut().enumerate() {
            if zero_beard_slider(s, rg) {
                written.remove(write_slider_value_path(at, &mut path));
            }
        }
    }
    moved(sliders, written)
}

/// The value the Beard slider must exceed to be a beard (`CharGenUpdateBeardMessage` 0x00737050 at 0x0073709C: the
/// float 1e-6 at 0x00B1AB70 compared with the slider's value).
pub(super) const BEARD_THRESHOLD: f32 = 1e-6;

/// The Tattoo slider's id (DAOLib dev/CHARGEN.md's tables).
pub const TATTOO_SLIDER: u8 = 0x22;

/// The Beard slider's id, whose place `AddAppearanceSlider` 0x00739B10 keeps at +0x114 (the id compared at
/// 0x00739CDD-0x00739CFA) for `CharGenUpdateBeardMessage` 0x00737050 to read.
pub(super) const BEARD_SLIDER: u8 = 0x2A;

/// Whether the head has a beard: the Beard slider's ([`BEARD_SLIDER`]) value, as the movie moved it or as read back,
/// above [`BEARD_THRESHOLD`]; with no Beard slider (`AddAppearanceSlider` 0x00739B10 keeps +0x114 at -1) there is none.
/// This is `GUICharGen::HandleMessage_CharGenUpdateBeardMessage`'s rule (0x00737050: a beard sets groups 5 and 6, Mouth
/// and Jaw / Cheeks, not enabled, none sets them enabled), kept as state read by the groups' `Enabled`
/// (`AppearanceView::beard`) rather than as a message.
pub fn bearded(sliders: &[Slider], moved: &[(u8, f32)]) -> bool {
    let beard = moved
        .iter()
        .find(|(id, _)| *id == BEARD_SLIDER)
        .map(|(_, v)| *v)
        .or_else(|| sliders.iter().find(|s| s.id == BEARD_SLIDER).map(|s| s.value));
    beard.is_some_and(|b| b > BEARD_THRESHOLD)
}
