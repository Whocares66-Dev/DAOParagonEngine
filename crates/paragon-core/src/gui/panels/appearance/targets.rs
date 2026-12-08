//! Morph slider scales and the eye, nose, and paired mesh targets they control.

/// Each morph slider's targets, as 0x00808510 weighs them: the models its negative half moves and its positive half's
/// (the eyes' sliders move the face's, the eyes' and the lashes' meshes alike).
pub(super) const PAIRS: [(u8, &[&str], &[&str]); 29] = [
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

/// The eye shapes by race and gender (0x007FE330, four each): the face's and the lashes' target of each, and its
/// weight.
pub(super) const EYE_SHAPES: [[(&str, &str, f32); 4]; 6] = [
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

/// How many nose shapes the hero's race and gender index offers: the Nose slider's top
/// (`GUIPaperdoll::GetNoseShapeCount` 0x007FE610, a jump table at 0x007FE61A over the index `GetHeroRaceGenderIndex`
/// 0x007FDCF0 answers), and 0 for any other index (0x007FE633).
pub(super) fn get_nose_shape_count(race_gender: u8) -> usize {
    NOSE_SHAPE_COUNTS.get(usize::from(race_gender)).copied().unwrap_or(0)
}

/// The nose shapes by race and gender (0x007FE650; as many as 0x007FE610 counts: 6, 4, 6, 6, 5, 6): the face's target
/// of each and its weight. The dwarf woman's list names UH_CDF_01a_0 twice, as the exe does.
pub(super) const NOSE_SHAPES: [&[(&str, f32)]; 6] = [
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

/// A morph slider's two scales for a race and gender (0x007FDD00): the weight of its negative half's end and of its
/// positive half's, 1 and 1 where the exe has none. The elf man's (4) falls through to the elf woman's for an id it
/// does not list, as the exe's switch does.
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

/// Whether a morph slider runs inverted (Cheek Shallow / Full, 0xD) and whether it is signed (all but Ear Size, 0x20):
/// the flags each setter gives 0x007FEBB0 and each getter 0x007FE9E0.
pub fn flags(id: u8) -> (bool, bool) {
    (id == 0xD, id != 0x20)
}

/// Whether a slider is one of the morph weights (0 to 0x21 but the eye colour, the eye shadow, the eye shape and the
/// nose shape).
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

/// The morph sliders' and the eye and nose shapes' values as 0x00805F20 reads them back from a preset's targets: a
/// pair's positive target's weight less its negative one's (the face's target for the eyes' sliders), a shape the first
/// of the race and gender's whose target weighs more than 0.001, counted from 1 (0 for none).
pub fn read_back(rg: u8, models: &[(String, f32)]) -> Vec<(u8, f32)> {
    let weight_of = |name: &str| {
        models
            .iter()
            .find(|(m, _)| m.eq_ignore_ascii_case(name))
            .map_or(0.0, |(_, w)| *w)
    };
    let mut out = Vec::with_capacity(PAIRS.len() + 2);
    out.extend(PAIRS.iter().map(|(id, negative, positive)| {
        let side = |names: &[&str]| names.first().map_or(0.0, |n| weight_of(n));
        (*id, side(positive) - side(negative))
    }));
    let rg = usize::from(rg.min(5));
    let eye = EYE_SHAPES[rg]
        .iter()
        .position(|(face, _, _)| weight_of(face) > 0.001)
        .map_or(0.0, |i| (i + 1) as f32);
    let nose = NOSE_SHAPES[rg]
        .iter()
        .position(|(face, _)| weight_of(face) > 0.001)
        .map_or(0.0, |i| (i + 1) as f32);
    out.push((EYE_SHAPE_SLIDER, eye));
    out.push((NOSE_SHAPE_SLIDER, nose));
    out
}

/// The weight a slider target's mesh base target holds after `SetSliderTargetWeight` (0x00807F10) sets the target to
/// `weight` with keep false: the weight the base held, plus the weight of the NAMED target read by
/// `GetMorphTargetWeight` (0x00807FB6; its name is the argument loaded into EBX at 0x00807F99, not the base's: the base
/// is not doubled) added to it (0x00807FC6), then minus the new weight added (0x00808001).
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
pub(super) const EYE_SHAPE_SLIDER: u8 = 0xA;
/// The nose shape slider's id: its value is the editor's +0x270 (+0x1F8 + 4 * 0x1E), read at 0x00809734.
pub(super) const NOSE_SHAPE_SLIDER: u8 = 0x1E;

/// The weight a slider's value puts on one side's target (`SetSliderTargetWeight` 0x00807F10, 0x00807F38 to
/// 0x00807F71): the positive side takes the value, or 0 where it is below 0; the negative side takes the value negated,
/// or 0 where it is above 0.
pub(super) fn slider_side_weight(value: f32, positive: bool) -> f32 {
    match positive {
        true if value < 0.0 => 0.0,
        true => value,
        false if value > 0.0 => 0.0,
        false => -value,
    }
}

/// `GUI::GUIPaperdoll::ApplySliderValues` (0x00808510): the slider targets' weights, in the order to set them through
/// `SetSliderTargetWeight` (0x00807F10, keep false: the mesh's base target, [`slider_base_of`], takes back the target's
/// old weight and loses the new one, [`slider_base_weight`]). `value` is the value a slider stands at (+0x1F8 + 4 *
/// id), none for one the editor does not hold.
///
/// First every slider target, eye shape and nose shape is set to 0: the preset's own targets with the sliders' taken
/// out (`KeepNonSliderTargets` 0x0080AB30, kept at +0x1E8 and copied back with keep, 0x0080855F), with the shapes
/// zeroed as 0x00808C21 and 0x008096D0 do. Then each slider of [`PAIRS`] puts its value on its two sides
/// ([`slider_side_weight`]), and the eye and nose shape values, cut toward zero (`FISTP` under a truncating control
/// word, 0x00808CE3, 0x00809750), pick shape n - 1 of [`EYE_SHAPES`] (face and lashes) and [`NOSE_SHAPES`] with its
/// weight; 0 picks none.
///
/// The build's call (`BuildMorphRecipe` 0x00809980, 0x008099BC) passes keep true, which sets each target without giving
/// its old weight back to the base (0x00807F9D): the old weight is 0 there, the kept targets having had the sliders'
/// taken out, so the writes here, each made with keep false after the zeroing, end at the same weights.
///
/// Left as they are:
/// - The exe's order (the sliders 0 to 6, the eye shapes, 0xB to 0x1D, the nose shapes, 0x1F to 0x21, and the positive
///   side first for 0xE, 0x10, 0x11, 0x19, 0x1C, 0x1D and 0x20) is not kept: every target is zeroed first, and the
///   weights each target and base end at do not depend on the order.
/// - A shape value below 0 or past the list (the low dword of the `FISTP` taken unsigned, only 0 skipped at 0x00808CF5
///   and 0x00809762) picks none here; the shape sliders are whole numbers from 0 to the list's count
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
