use super::presets::{
    FACE_NODE, FACIAL_HAIR_COLOUR, FACIAL_HAIR_WEIGHTS, HEAD_PRESET_HEADER_SIZE, HEAD_PRESET_MAGIC,
    HEAD_PRESET_VERSION, load_head_preset,
};
use super::recipe::{
    BEARD_PART, BEARD_TARGET_THRESHOLD, BEARDLESS, RESET_FACIAL_HAIR_COLOUR, RESET_FACIAL_HAIR_COMPONENT,
    beard_takes_out,
};
use super::sliders::{
    BEARD_SLIDER, BEARD_THRESHOLD, BEARD_ZEROED, EXPRESSION_MAX, NO_EYEBROWS, RECIPE_COMPONENT_SET,
    RECIPE_INTENSITY_DEFAULT,
};
use super::targets::{
    EYE_SHAPE_SLIDER, EYE_SHAPES, NOSE_SHAPE_SLIDER, NOSE_SHAPES, PAIRS, get_nose_shape_count, slider_side_weight,
};
use super::tattoos::{
    RACIAL_DWARF, RACIAL_ELF, RACIAL_HUMAN, TATTOO_DEFAULT_COMPONENT, TATTOO_MASK, TATTOO_WORN_THRESHOLD,
};
use super::view::BEARD_GROUPS;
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

/// With no preset file the reset's every write stands: tints 6 to 9 the first tattoo colour (`SetTattooColor(0)` at
/// 0x0080812D takes the list's first entry into each of the slots, an empty list gives ""), the tattoo vectors 1 to
/// 4 (1, 1, 1, 1), the facial hair colour (0.08, 0.04, 0.05, 1) and the stubble's component 4 at 0; nothing else:
/// the three base targets added at 0 (0x0080815C, 0x00808198, 0x008081D4) are erased within 0.001 of 0
/// (0x00807EEC), so no morph target and no texture is written.
#[test]
fn reset_morph_editor_with_no_file_gives_every_write() {
    assert_eq!(reset_morph_editor(None, &colours()), reset_all("c0"));
    assert_eq!(reset_morph_editor(None, &[]), reset_all(""));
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

/// 0x00802AB0 four times: mml_vTattooParameters vectors 1 to 4 to (1, 1, 1, 1); vector 0 untouched. A file with
/// three vectors keeps 1 and 2 and takes 3 and 4.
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

/// The facial hair colour (0x00808445: 0x00B26070, 0x00B26074, 0x00AF88AC, 1) is the reset's only where the file
/// has none.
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

/// SetMorphMaterialFloat at 0x008084C9: g_vFacialHairWeights' component 4 alone to 0, where the file has no vector
/// 1; a file with only vector 0 still takes it.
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

/// `SetTattooIntensity`'s component for a value over a list of `n` entries (components 10, 11, ...); each row's
/// case is the rule, with the exe's addresses.
#[test]
fn set_tattoo_intensity_takes_the_entrys_component() {
    let rows: [(&str, usize, f32, Option<i32>); 15] = [
        ("0x00803CC2: a value below the threshold writes nothing", 3, 0.0, None),
        ("below the threshold", 3, TATTOO_WORN_THRESHOLD / 2.0, None),
        ("below the threshold", 3, -1.0, None),
        (
            "0x00803CBF: TEST AH,0x41 lets an equal value through",
            3,
            TATTOO_WORN_THRESHOLD,
            Some(10),
        ),
        ("0x00803CD0, 0x00803CE1: an empty list writes nothing", 0, 1.0, None),
        ("an empty list writes nothing", 0, 5.0, None),
        (
            "0x00803D34: the intensity goes to the entry's component",
            4,
            1.0,
            Some(11),
        ),
        ("the entry's component", 4, 3.0, Some(13)),
        ("0x00803CFC: the place is truncated, not rounded", 4, 2.9, Some(12)),
        ("truncated", 4, 0.6, Some(10)),
        (
            "0x00803D26: a place at or past the end takes the default entry's component",
            3,
            3.0,
            Some(TATTOO_DEFAULT_COMPONENT),
        ),
        ("past the end", 3, 100.0, Some(TATTOO_DEFAULT_COMPONENT)),
        (
            "0x00803CBF, 0x00803D0B: NaN goes on and its integer indefinite is entry 0",
            3,
            f32::NAN,
            Some(10),
        ),
        ("past the 64-bit integers is the indefinite too", 3, 1e20, Some(10)),
        ("2^32's low dword is 0", 3, 4_294_967_296.0, Some(10)),
    ];
    for (case, n, value, want) in rows {
        assert_eq!(set_tattoo_intensity(value, &intensity_list(n)), want, "{case}: {value}");
    }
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

/// `SetTattoo` from the place `was` to `value` over `tattoos()` at intensity 0.5; each row's case is the rule, with
/// the exe's addresses.
#[test]
fn set_tattoo_edits_the_old_and_the_new_tattoo() {
    let default = || param(TATTOO_DEFAULT_COMPONENT, 0.0);
    let rows: Vec<(&str, f32, f32, Vec<Edit>)> = vec![
        (
            "0x00803AB9: the old tattoo's component is set to 0 first, then the new mask, then the intensity",
            2.0,
            1.0,
            vec![param(3, 0.0), mask("M1"), param(2, 0.5)],
        ),
        (
            "the old component first, the empty name for entry 0 (0x00803B72)",
            3.0,
            0.0,
            vec![param(1, 0.0), mask("")],
        ),
        (
            "the new mask is set even when empty (0x00803B72)",
            2.0,
            0.0,
            vec![param(3, 0.0), mask("")],
        ),
        (
            "the new mask is set (0x00803B72)",
            0.0,
            2.0,
            vec![param(0, 0.0), mask("M2"), param(3, 0.5)],
        ),
        (
            "0x00803BE5, 0x00803C34: the intensity goes to the new tattoo's component where its mask is not empty",
            1.0,
            3.0,
            vec![param(2, 0.0), mask("M3"), param(1, 0.5)],
        ),
        (
            "no intensity with an empty mask",
            1.0,
            0.0,
            vec![param(2, 0.0), mask("")],
        ),
        (
            "0x00803A3C, 0x00803AF8, 0x00803BAD: both places are cut to a whole number, not rounded",
            1.9,
            2.9,
            vec![param(2, 0.0), mask("M2"), param(3, 0.5)],
        ),
        ("both places cut", 0.6, 0.9, vec![param(0, 0.0), mask("")]),
        (
            "0x00803A66, 0x00803B28, 0x00803BD7: a place past the end is the default entry (no mask, component 0), by the \
             unsigned comparison",
            -1.0,
            4.0,
            vec![default(), mask("")],
        ),
        (
            "a negative place is the default entry",
            100.0,
            -2.0,
            vec![default(), mask("")],
        ),
    ];
    for (case, was, value, want) in rows {
        assert_eq!(
            set_tattoo(was, value, 0.5, &tattoos()),
            want,
            "{case}: {was} to {value}"
        );
    }
    // 0x00803A06, 0x00803A13: with no tattoo list the value is only kept; nothing is written.
    assert!(set_tattoo(0.0, 1.0, 1.0, &[]).is_empty());
    assert!(set_tattoo(2.0, 0.0, 0.5, &[]).is_empty());
}

/// LoadHeadPresetFile's race rule (0x0080AAF7): a Dalish elf, from the reset's tattoo and intensity, wears the
/// list's entry 1 (UH_TAT_ED1_0T on component 2) at intensity 1, entry 0's component zeroed first; a dwarf
/// commoner's entry 1 is UH_PMT_001_0T on component 3.
#[test]
fn set_tattoo_from_the_reset_gives_the_dalish_elf_and_the_dwarf_commoner_their_mark() {
    for (race, background, name, component) in [
        (RACIAL_ELF, 1, "UH_TAT_ED1_0T", 2),
        (RACIAL_DWARF, 2, "UH_PMT_001_0T", 3),
    ] {
        assert!(default_tattoo(race, background));
        let list = tattoo_list(race, background, &[]);
        assert_eq!(
            set_tattoo(RESET_TATTOO, DEFAULT_TATTOO, RESET_TATTOO_INTENSITY, &list),
            vec![param(0, 0.0), mask(name), param(component, 1.0)]
        );
    }
}

/// SetTattoo and SetTattooIntensity (0x00803C80) pick the same entry for a value: the intensity's component is the
/// one SetTattoo wrote it to.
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

/// `SetTattooColor` picks the colour of the value's whole part from a list of four; each row's case is the rule.
#[test]
fn set_tattoo_color_picks_the_entry_by_the_values_whole_part() {
    let list = colors(4);
    let rows: [(&str, f32, &str); 13] = [
        (
            "0x00804F72: the control word truncates for the FISTP, so the value is cut, not rounded",
            1.6,
            "C1",
        ),
        ("cut, not rounded", 2.99, "C2"),
        ("a whole value picks its entry", 0.0, "C0"),
        ("a whole value picks its entry", 3.0, "C3"),
        (
            "`JNC` 0x00804FC6: at or past the count is `s_default`, the empty name",
            4.0,
            "",
        ),
        ("past the count", 100.0, ""),
        (
            "the low dword of a negative whole number, compared unsigned, is past any count",
            -1.0,
            "",
        ),
        ("a negative whole number is past any count", -5.5, ""),
        ("above -1 the cut is 0", -0.5, "C0"),
        ("the integer indefinite's low dword is 0", f32::NAN, "C0"),
        ("out of the 64-bit integers: the indefinite", 1e20, "C0"),
        ("out of the 64-bit integers: the indefinite", -1e20, "C0"),
        ("2^32's low dword is 0", 4_294_967_296.0, "C0"),
    ];
    for (case, value, want) in rows {
        assert_eq!(set_tattoo_color(value, &list), want, "{case}: {value}");
    }
    // 0x00804FAA: an empty list gives `s_default`.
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

/// `BuildMorphRecipe` 0x00809980 (0x00809C1E): only a target holding more than 0.001 either way is taken out by a
/// beard.
#[test]
fn build_morph_recipe_takes_out_a_beards_targets_above_the_threshold() {
    assert!(beard_takes_out(0.002));
    assert!(beard_takes_out(-0.002));
    assert!(!beard_takes_out(0.001));
    assert!(!beard_takes_out(0.0));
}

/// `SetBlushColor` 0x00805AE0 and its two siblings: a non-empty tint takes the stored intensity into the mask, an
/// empty one 0.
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
/// `GUIPaperdoll::SetSliderTargetWeight` 0x00807F10 (keep false, 0x00807F94): the base takes back the named
/// target's old weight and loses the new one; two sliders in a row leave the base at minus the sum of the targets
/// now held.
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

/// The models a run of slider writes leaves, from `start`, each write as `SetSliderTargetWeight` 0x00807F10 makes
/// it with keep false: the base takes back the target's old weight and loses the new one, then the target is set.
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

/// The writes 0x00808510 makes for a human man (race and gender 0) with the given values, none for every other
/// slider.
fn applied(values: &[(u8, f32)]) -> Vec<(String, f32)> {
    applied_for(0, &[], values)
}

fn applied_for(rg: u8, start: &[(&str, f32)], values: &[(u8, f32)]) -> Vec<(String, f32)> {
    let writes = apply_slider_values(rg, |id| values.iter().find(|(i, _)| *i == id).map(|(_, v)| *v));
    run_writes(start, &writes)
}

/// `SetSliderTargetWeight` 0x00807F10 (0x00807F38 to 0x00807F71): a positive value goes onto the positive side and
/// the negative side takes 0; slider 0's positive side is UH_MTH_14a_0, its negative UH_MTH_05a_0 (0x00808564,
/// 0x008085AE).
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

/// The sliders 0x00808510 reads, by their offsets into the values (4 * id): 0 to 6, 0xB to 0x1D and 0x1F to 0x21,
/// the cheek's 0xD (0x00808EBA) and 0xF (0x00808F6C) with a positive side alone; each moves its PAIRS targets.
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

/// The eye sliders (4 to 6) move the face's, the eyes' and the lashes' target alike, each against its own mesh's
/// base (mesh 0, 1, 2 at 0x00808774 to 0x00808837).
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

/// Each target set lowers its mesh's base by its weight, the base having taken its old weight back first: the base
/// ends at its start, plus the old weights of the targets set, less their new ones.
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

/// Every nose shape of the race and gender (`GetNoseShapeCount` 0x007FE610) is set to 0 (0x008096D0), then the
/// value n picks shape n - 1 with its weight (0x00809792).
#[test]
fn apply_slider_values_sets_the_chosen_nose_shape() {
    let noses = NOSE_SHAPES[1];
    assert_eq!(noses.len(), get_nose_shape_count(1));
    let start = [(noses[0].0, 0.5)];
    let m = applied_for(1, &start, &[(NOSE_SHAPE_SLIDER, 3.0)]);
    assert_eq!(weight_of(&m, noses[0].0), 0.0);
    assert_eq!(weight_of(&m, noses[2].0), noses[2].1);
}

/// The shape values are cut toward zero, not rounded (`FISTP` under a truncating control word, 0x00808CE3): 1.9
/// picks the first shape, 0.9 none.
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

/// `KeepNonSliderTargets` 0x0080AB30: `ApplySliderValues` with every value 0 (the 200 bytes cleared at 0x0080AB4B)
/// and keep false (0x0080AB53), from a preset's targets `start`.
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

/// The build after the keep: `ApplySliderValues` with keep true copies the kept targets back (0x0080855F) and
/// writes with `SetSliderTargetWeight` keep true, which skips the give-back (0x00807F9D) but lowers the base by the
/// new weight (0x00808001). That is the head Paragon makes by writing with keep false from the preset itself.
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

/// A morph config's lists as paragon-assets's `MorphConfig` keeps them: by kind, the race and gender for the lists kept
/// per race (none for a list for all), the entries.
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
        // A race with no beards has no list (chargenmorphcfg.xml has none for women and elves): not one empty
        // entry.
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

/// The counts the game showed (Eluvian, 2026-10-22): 51 sliders for a human male, 55 for a female, 49 for an elf
/// male (no beard, no stubble), the labels that pair with them.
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
/// slider (0x22) runs to that count less 0.999 (0x0080BC0F): a human's 9 give 8.001, a dwarf noble's 5 give 4.001,
/// and a hero with nothing of their own takes 1 + 4 for each of the config's 9 masks, 37, giving 36.001.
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
/// built for every hero (0x00804390) before it is counted, so the count is never 0: a hero with nothing of their
/// own and no tattoos in the config still has the none entry, plus the four of the empty first entry the config's
/// `Load` (0x00802290) gives every list: 5, the slider's top 4.001, not the -0.999 of an unbuilt list.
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

/// `AddAppearanceSlider` 0x00739B10: an id with no definition built for the hero (0x0080ADA0) adds no slider (the
/// loop runs out to 0x00739D00): no beard or stubble for a woman, no make-up for a man, neither beard nor stubble
/// for an elf man (no beards list), and never 0x37 (added at 0x0073A43C, never built).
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

/// 0x0080ADD1 to 0x0080BC08: the morph sliders run -1 (the float at 0x00AE2E00) to 1, not whole numbers, each with
/// its own label, whatever the hero.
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

/// FLDZ at 0x0080B2F4 and 0x0080B3CE: Cheek Shallow/Full (0xD) and Cheek Width (0xF) run 0 to 1, not -1. 0x0080C043
/// to 0x0080C35B: the portrait's camera sliders run their fixed ranges, not whole numbers; the backdrop 1 to 20,
/// whole numbers.
#[test]
fn build_slider_entries_cheek_and_portrait_ranges() {
    let s = built(&config(), 3, 2, 5, 0.0);
    for (id, label, min, max, integral) in [
        (0xD, "374740", 0.0, 1.0, false),
        (0xF, "374738", 0.0, 1.0, false),
        (0x32, "374751", -30.0, 30.0, false),
        (0x33, "374752", -45.0, 45.0, false),
        (0x34, "374753", 0.5, 0.72, false),
        (0x35, "374754", -0.036, 0.036, false),
        (0x36, "374755", -0.02, 0.1, false),
        (0x38, "374756", 1.0, 20.0, true),
    ] {
        assert_eq!(spec(&s, id), (label.to_owned(), min, max, integral), "slider {id:#x}");
    }
    // The human man's cheeks run 0 to 1 as well.
    let s = built(&config(), 3, 1, 5, 0.0);
    assert_eq!(spec(&s, 0xD), ("374740".into(), 0.0, 1.0, false));
    assert_eq!(spec(&s, 0xF), ("374738".into(), 0.0, 1.0, false));
}

/// The ranges every hero's Eye Shape, Tattoo Intensity and Eyebrows sliders run; each row's case is the rule, with
/// the exe's addresses.
#[test]
fn build_slider_entries_fixed_ranges_of_every_hero() {
    let rows: [(&str, u8, &str, f32, f32, bool); 3] = [
        (
            "0x0080AFA3: Eye Shape runs 0 to 4 (the float at 0x00ADEF1C), whole numbers",
            0xA,
            "374713",
            0.0,
            4.0,
            true,
        ),
        (
            "0x0080BD94: Tattoo Intensity runs 0.4 (the float at 0x00B169EC) to 1, not whole numbers",
            0x24,
            "374703",
            0.4,
            1.0,
            false,
        ),
        (
            "0x0080BE18: Eyebrows runs -1 to 3 (0x00AE7130), whole numbers",
            0x25,
            "374708",
            -1.0,
            3.0,
            true,
        ),
    ];
    for (race, gender, background) in HEROES {
        let s = built(&config(), race, gender, background, 0.0);
        for (case, id, label, min, max, integral) in rows {
            assert_eq!(
                spec(&s, id),
                (label.to_owned(), min, max, integral),
                "{case}: slider {id:#x}"
            );
        }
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

/// 0x0080C435 / 0x0080C453: a man whose race and gender's beards list is empty gets no Beard slider, and the hair
/// colour is labelled Hair Color (374707), whatever his race.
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

/// 0x0080C7FB: an elf man (racial type 2) gets no Stubble, and the eyebrow colour is labelled Eyebrow Color
/// (374711), even with a beards list.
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

/// 0x0080C40E: any gender but 1 (`GetGender` 0x006A3650) takes the other branch: no beard and no stubble, Hair
/// Color (374707) and Eyebrow Color (374711), whatever the race or the beards list.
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

/// 0x0080C973 to 0x0080CD27: any gender but 1 gets the make-up: each colour 0 to its list's count less 1, whole
/// numbers, each intensity 0 to 1, not whole numbers.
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

/// Outside the gender branch every hero gets the same sliders: 0 to 7, 0xA to 0x25, 0x28, 0x29, 0x2B, 0x27, 0x2C,
/// 0x2D and 0x32 to 0x39, but never 0x37.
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

/// `AddAppearanceSlider` 0x00739B10: each defined id adds one slider at the list's end (0x00739CB1 / 0x00739CD8),
/// so the sliders run in the caller's call order (0x00739D20), each in the group the call gives (0x00739C23).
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
/// (+0x44) and maximum (+0x48), and its value from the definition's getter on the paperdoll (0x00739C15): the
/// Preset slider's getter `GetHeadPreset` returns the value kept.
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

/// `AddAppearanceSlider` 0x00739B10 keeps the Beard slider's (0x2A) place at +0x114 (0x00739CDD-0x00739CFA), -1
/// with none; `CharGenUpdateBeardMessage` 0x00737050 reads the beard there. With no beard slider there is no beard,
/// and the Mouth and Jaw / Cheeks groups stay enabled.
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

/// `CharGenUpdateBeardMessage` 0x00737050, read by the sentence at each block.
#[test]
fn handle_message_char_gen_update_beard_message() {
    // The Beard slider's value above 1e-6 (0x0073709C against 0x00B1AB70) is a beard, and groups 5 and 6 are set
    // not enabled.
    assert!(bearded(&[beard_slider(1.0)], &[]));
    assert!(bearded(&[beard_slider(BEARD_THRESHOLD * 2.0)], &[]));
    let enabled = group_enabled(true);
    for g in BEARD_GROUPS {
        assert_eq!(enabled[g], "0");
    }
    // A value at or below 1e-6 (TEST AH,0x41 at 0x007370A4 takes equal and less) is no beard, and groups 5 and 6
    // are set enabled.
    assert!(!bearded(&[beard_slider(BEARD_THRESHOLD)], &[]));
    assert!(!bearded(&[beard_slider(0.0)], &[]));
    assert!(!bearded(&[beard_slider(-1.0)], &[]));
    let enabled = group_enabled(false);
    for g in BEARD_GROUPS {
        assert_eq!(enabled[g], "1");
    }
    // It compares the slider's value itself, not a list entry: 0.3 (which would round to the empty first beard) and
    // a value past any list's end are beards.
    assert!(bearded(&[beard_slider(0.3)], &[]));
    assert!(bearded(&[beard_slider(100.0)], &[]));
    // It reads the slider's current value: one the movie moved wins over the one it was built with.
    assert!(bearded(&[beard_slider(0.0)], &[(BEARD_SLIDER, 2.0)]));
    assert!(!bearded(&[beard_slider(2.0)], &[(BEARD_SLIDER, 0.0)]));
    assert!(!bearded(&[beard_slider(0.0)], &[(0x29, 2.0)]));
    // With +0x114 below 0 (JL at 0x0073705D): no Beard slider is no beard.
    let mut other = beard_slider(3.0);
    other.id = 0x29;
    assert!(!bearded(&[other], &[]));
    assert!(!bearded(&[], &[]));
    // It switches only groups 5 and 6.
    assert_eq!(BEARD_GROUPS, [5, 6]);
    for beard in [false, true] {
        for (g, e) in group_enabled(beard).iter().enumerate() {
            if !BEARD_GROUPS.contains(&g) {
                assert_eq!(e, "1");
            }
        }
    }
}

/// `AddAppearanceSlider` 0x00739B10 takes the first definition with the id (the loop breaks there, 0x00739B87):
/// each id is on the screen once.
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

/// `LoadHeadPreset` 0x0080AC50 through `preset`: the hero's race and gender's list, the value cut (1.7 the second),
/// and the empty name of a value past the end or below -1 (0x0080AD21) is no file to load.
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

/// `GetRaceGenderIndex` (0x007FDCA0): a dwarf (racial type 1) is 2, an elf (2) 4, any other racial type the human's
/// 0, plus one for a gender not 1: only gender 1 is male, 0, 2 and any other gender add the female's one.
/// `GetHeroRaceGenderIndex` (0x007FDCF0) is it of the paperdoll's hero (+0x58): the six heroes' indices, human 0
/// and 1, dwarf 2 and 3, elf 4 and 5, male before female.
#[test]
fn race_gender_index_by_racial_type_and_gender() {
    for (race, gender, index) in [(3, 1, 0), (3, 2, 1), (1, 1, 2), (1, 2, 3), (2, 1, 4), (2, 2, 5)] {
        assert_eq!(race_gender(race, gender), index, "race {race} gender {gender}");
    }
    for race in [0, -1, 4, 100] {
        assert_eq!(race_gender(race, 1), 0, "race {race}");
        assert_eq!(race_gender(race, 2), 1, "race {race}");
    }
    for race in [1, 2, 3] {
        let male = race_gender(race, 1);
        for gender in [0, 2, 3, 255] {
            assert_eq!(race_gender(race, gender), male + 1, "race {race} gender {gender}");
        }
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

/// 0x007FDD00 stores 1 into both scales first (0x007FDD07, 0x007FDD0E): an id a table does not list, an id past
/// 0x21 (the `JA` at each switch) and an index past 5 (0x007FDD18) leave 1 and 1. The elf man falls to the elf
/// woman's switch, so his own unlisted ids are tested in `get_morph_slider_scales_elf_man`.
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

/// The race and gender switches of 0x007FDD00 (index 0 human man, 1 human woman, 2 dwarf man, 3 dwarf woman, 4 elf
/// man, 5 elf woman). The dwarf man's has six groups, the rest 1 and 1; the elf man's unlisted ids up to 0x21 fall
/// to the elf woman's switch, and one neither lists keeps 1 and 1.
#[test]
fn get_morph_slider_scales_by_race_and_gender() {
    for (rg, table) in [
        (0, MAN),
        (1, WOMAN),
        (2, DWARF),
        (3, DWARF_WOMAN),
        (4, ELF),
        (5, ELF_WOMAN),
    ] {
        assert_scales(rg, table);
    }
    assert_eq!(scales(2, 2), (1.0, 1.0));
    assert_eq!(scales(2, 0x1D), (1.0, 1.0));
    for id in unlisted(ELF) {
        assert_eq!(scales(4, id), scales(5, id), "id {id:#x}");
    }
    assert_eq!(scales(4, 0x17), (0.2, 0.5));
    assert_eq!(scales(4, 0x1E), (1.0, 1.0));
}

/// `SliderWeightFromValue` (0x007FEBB0) scales a signed slider's negative half by lo and its positive half by hi,
/// the hero's own race and gender's (0x007FDD00): the ends of the human man's 6 are -0.5 and 0.3, the dwarf man's
/// -0.3 and 0.3; the elf man's 0x17 takes the elf woman's 0.5 top; `SliderValueFromWeight` (0x007FE9E0) shows them
/// as -1 and 1.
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

/// A morph slider's value made a weight and shown again is the value (0x007FEBB0 and 0x007FE9E0), for the signed,
/// the inverted and the unsigned ones; a preset's pair reads back as its positive target less its negative.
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

/// `SliderValueFromWeight` (0x007FE9E0) of a weight, by the hero's race and gender index `rg` (its scales,
/// `GetMorphSliderScales` 0x007FDD00 at 0x007FE9EF) and the slider `id`; each row's case is the rule.
#[test]
fn slider_value_from_weight() {
    let rows: &[(&str, u8, u8, f32, f32)] = &[
        (
            "signed, below -0.001: the weight over lo, floored at -1 (0x007FEA31); the human man's 6 has lo 0.5",
            0,
            6,
            -0.25,
            -0.5,
        ),
        ("the weight over lo", 0, 6, -0.5, -1.0),
        ("floored at -1", 0, 6, -2.0, -1.0),
        ("just below the dead zone", 0, 6, -0.0015, -0.003),
        (
            "signed, above 0.001: the weight over hi, capped at 1 (0x007FEA87); the human man's 6 has hi 0.3",
            0,
            6,
            0.15,
            0.5,
        ),
        ("the weight over hi", 0, 6, 0.3, 1.0),
        ("capped at 1", 0, 6, 0.9, 1.0),
        ("just above the dead zone", 0, 6, 0.0015, 0.005),
        (
            "signed and inverted (0xD; the human woman's scales 1.0 and 0.7): the weight is taken from its half's scale \
             first (0x007FEA21, 0x007FEA77), so hi shows as 0",
            1,
            0xD,
            0.7,
            0.0,
        ),
        ("inverted, half of hi", 1, 0xD, 0.35, 0.5),
        (
            "inverted: the positive half is only capped at 1, so it runs below -1",
            1,
            0xD,
            2.0,
            (0.7 - 2.0) / 0.7,
        ),
        (
            "inverted: the negative half is only floored at -1, so it runs past 1",
            1,
            0xD,
            -0.5,
            1.5,
        ),
        ("inverted, lo shows as 2", 1, 0xD, -1.0, 2.0),
        (
            "unsigned (Ear Size, 0x20; the human man's scales 0.2 and 1.0): 2 * (weight + lo) / (lo + hi) - 1 clamped to \
             -1..1 (0x007FEB12 to 0x007FEB94)",
            0,
            0x20,
            -0.2,
            -1.0,
        ),
        ("unsigned, the middle", 0, 0x20, 0.4, 0.0),
        ("unsigned, the top", 0, 0x20, 1.0, 1.0),
        ("unsigned, a quarter", 0, 0x20, 0.1, -0.5),
        ("unsigned, clamped below", 0, 0x20, -0.5, -1.0),
        ("unsigned, clamped above", 0, 0x20, 2.0, 1.0),
        ("the dwarf woman's 6 has lo 0.6, the human man's 0.5", 3, 6, -0.3, -0.5),
        ("the human man's 6", 0, 6, -0.3, -0.6),
        (
            "the elf man's 0x20 has scales 0.4 and 1.0",
            4,
            0x20,
            -0.2,
            2.0 * 0.2 / 1.4 - 1.0,
        ),
    ];
    for &(case, rg, id, w, want) in rows {
        let got = shown(rg, id, w);
        assert!(
            near(got, want),
            "{case}: rg {rg} id {id:#x} weight {w}: {got}, want {want}"
        );
    }
    // The clamps give exactly -1 and 1.
    assert_eq!(shown(0, 6, -2.0), -1.0, "floored at -1");
    assert_eq!(shown(0, 6, 0.9), 1.0, "capped at 1");
    assert_eq!(shown(0, 0x20, -0.5), -1.0, "unsigned, clamped below");
    assert_eq!(shown(0, 0x20, 2.0), 1.0, "unsigned, clamped above");
    // Signed, from -0.001 to 0.001 both ends taken (0x007FEA12, 0x007FEA69): 0, or 1 for the inverted Cheek Shallow
    // / Full (0xD).
    for w in [-0.001f32, -0.0005, 0.0, 0.0005, 0.001] {
        assert_eq!(shown(0, 6, w), 0.0, "w {w}");
        assert_eq!(shown(1, 0xD, w), 1.0, "w {w}");
    }
}

/// `SliderWeightFromValue` (0x007FEBB0) of a value, by the hero's race and gender index `rg` (its scales,
/// `GetMorphSliderScales` 0x007FDD00 at 0x007FEBBF) and the slider `id`; each row's case is the rule.
#[test]
fn slider_weight_from_value() {
    let rows: &[(&str, u8, u8, f32, f32)] = &[
        (
            "signed, a value below 0: lo times the value (0x007FEBDC); the human man's 6 has lo 0.5",
            0,
            6,
            -0.5,
            -0.25,
        ),
        ("lo times the value", 0, 6, -1.0, -0.5),
        (
            "signed, a value of 0 or above: hi times the value (0x007FEBF0); the human man's 6 has hi 0.3",
            0,
            6,
            0.5,
            0.15,
        ),
        ("hi times the value", 0, 6, 1.0, 0.3),
        ("0 itself takes hi, the compare at 0x007FEBD7", 0, 6, 0.0, 0.0),
        (
            "signed and inverted (0xD; the human woman's scales 1.0 and 0.7): the scale of the value's half less it times \
             the value (0x007FEC0A), so 0 gives hi",
            1,
            0xD,
            0.0,
            0.7,
        ),
        ("and 1 gives 0", 1, 0xD, 1.0, 0.0),
        ("inverted, half", 1, 0xD, 0.5, 0.35),
        ("inverted, negative half", 1, 0xD, -0.5, 1.5),
        (
            "unsigned (Ear Size, 0x20; the human man's scales 0.2 and 1.0): (value + 1) * 0.5 * (lo + hi) - lo (0x007FEC3E \
             to 0x007FEC57)",
            0,
            0x20,
            -1.0,
            -0.2,
        ),
        ("unsigned, the top", 0, 0x20, 1.0, 1.0),
        ("unsigned, the middle", 0, 0x20, 0.0, 0.4),
        ("unsigned, three quarters", 0, 0x20, 0.5, 0.7),
        ("the dwarf woman's 6 has lo 0.6, the human man's 0.5", 3, 6, -1.0, -0.6),
        (
            "the elf man's 0x20 has scales 0.4 and 1.0, the human man's 0.2 and 1.0",
            4,
            0x20,
            0.0,
            0.3,
        ),
    ];
    for &(case, rg, id, v, want) in rows {
        let got = weight(rg, id, v);
        assert!(
            near(got, want),
            "{case}: rg {rg} id {id:#x} value {v}: {got}, want {want}"
        );
    }
    assert_eq!(weight(0, 6, 0.0), 0.0, "0 itself takes hi: exactly 0");
}

/// `GetNoseShapeCount` (0x007FE610): 6, 4, 6, 6, 5, 6 shapes for the race and gender indexes 0 to 5 (the jump table
/// at 0x007FE61A), none for an index past 5 (0x007FE633).
#[test]
fn get_nose_shape_count_by_race_and_gender() {
    let counts: Vec<usize> = (0..=7).map(get_nose_shape_count).collect();
    assert_eq!(counts, [6, 4, 6, 6, 5, 6, 0, 0]);
    assert_eq!(get_nose_shape_count(0xFF), 0);
}

/// `BuildSliderEntries` (0x0080ADA0, at 0x0080B6BF) makes the count the Nose slider's (0x1E) top, from 0: a human
/// man's runs to 6, a human woman's to 4, a dwarf's to 6, an elf man's to 5, an elf woman's to 6.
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

/// `ReadSlidersFromRecipe` (0x00805F20) and `ApplySliderValues` (0x00808510) walk as many of a race and gender's
/// nose shapes (0x007FE650) as 0x007FE610 counts: each list holds that many, and the last of them reads back as the
/// count.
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

/// `ReadSlidersFromRecipe` (0x00805F20) reads the nose back as the first of 0x007FE650's shapes whose target
/// weighs, so the dwarf woman's fifth shape, which names the fourth's target again, reads back as the fourth (4).
#[test]
fn get_nose_shape_target_dwarf_woman_twice_named_reads_back_first() {
    let (name, w) = NOSE_SHAPES[3][4];
    let read = read_back(3, &[(name.to_owned(), w)]);
    let nose = read.iter().find(|(id, _)| *id == 0x1E).map(|(_, v)| *v);
    assert_eq!(nose, Some(4.0));
}

/// `GetEyeShapeTargets` (0x007FE330) takes entry shape + index * 4 of its 24: four codes a race and gender, the
/// face's target `UHM_<code>_0` and the lashes' `ULM_<code>_0`.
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

/// The weights 0x007FE330 stores at 0x007FE339 to 0x007FE4D9 (1, and the floats 0.8 at 0x00AF7610, 0.7 at
/// 0x00B03BF0, 0.6 at 0x00AF7618), four a race and gender.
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

/// `ReadSlidersFromRecipe` (0x00805F20) reads the Eye Shape slider (0xA) back as the first of the hero's own four
/// face targets weighing more than 0.001, counted from 1, 0 for none; the lashes and another race and gender's
/// targets count for nothing.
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

/// The tattoo list is the hero's own (0x00804390): a human 9 entries, a Dalish elf 17, a city elf 9, a Circle dwarf
/// only the config's.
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

/// 0x0080AA9A to 0x0080AAE6: the tattoo is given only for background 1 with racial type 2, or background 2 with
/// racial type 1; every other race and background, the human's included, goes on to 0x0080AB03 with none.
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
/// 0x0080AA8F), so it wears entry 1 of the hero's own list: the Dalish elf's ED1 at component 2, the dwarf
/// commoner's PMT_001 at component 3, whatever the config's tattoos.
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

/// `BuildTattooList` 0x00804390 rebuilds the list from none (0x008043C2, 0x008043E4): whatever the hero, entry 0 is
/// the empty mask, component 0, and only one such leads. The marks follow by race and background; each row's case
/// is the rule, with the exe's addresses, and lists the (race, background) pairs it holds for.
#[test]
fn build_tattoo_list_by_race_and_background() {
    let none = || vec![("", 0)];
    let rows: Vec<(&str, Vec<(i32, i32)>, Vec<(&str, i32)>)> = vec![
        (
            "0x00804445: a human takes H01 then H02, each 0 to 3, and nothing else, whatever the background",
            [1, 2, 5, 6].map(|b| (3, b)).to_vec(),
            [none(), human_marks()].concat(),
        ),
        (
            "0x0080443A: a Dalish elf (background 1) takes the elf's marks alone, ED1 in the order 2, 3, 0, 1",
            vec![(2, 1)],
            [none(), elf_marks()].concat(),
        ),
        (
            "0x008045E5: an elf of background 6 takes the human's marks, then the elf's",
            vec![(2, 6)],
            [none(), human_marks(), elf_marks()].concat(),
        ),
        (
            "0x008045F8: an elf of any background but 1 and 6 takes the human's marks only",
            [0, 2, 3, 4, 5, 7].map(|b| (2, b)).to_vec(),
            [none(), human_marks()].concat(),
        ),
        (
            "0x0080494E: a dwarf of background 5 (noble) takes DN1, 0 to 3",
            vec![(1, 5)],
            [none(), four("UH_PCT_DN1_0T")].concat(),
        ),
        (
            "0x00804A34: a dwarf of background 2 takes PMT_001 at component 3 alone, then DC1 0 to 3",
            vec![(1, 2)],
            [vec![("", 0), ("UH_PMT_001_0T", 3)], four("UH_PCT_DC1_0T")].concat(),
        ),
        (
            "0x00804A34: a dwarf of background 6 takes DN1 first",
            vec![(1, 6)],
            [
                none(),
                four("UH_PCT_DN1_0T"),
                vec![("UH_PMT_001_0T", 3)],
                four("UH_PCT_DC1_0T"),
            ]
            .concat(),
        ),
        (
            "0x00804B48: only a list holding none alone takes the config's names, each in order with 0 to 3: a dwarf of \
             another background and an unknown race do",
            vec![(1, 1), (1, 3), (1, 4), (0, 0), (4, 1), (-1, 6)],
            [none(), four("a"), four("b")].concat(),
        ),
    ];
    for (case, heroes, want) in rows {
        for (race, background) in heroes {
            assert_eq!(
                pairs(&tattoo_list(race, background, &config_ab())),
                want,
                "{case}: race {race} background {background}"
            );
        }
    }
    // A race with marks of its own never takes the config's.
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

/// A tattoo entry holds its own copy of the mask it is built with (0x007FEC70: wstring_copy into +0x00,
/// 0x007FECB3): the config's list dropped after the build leaves the entries' masks as they were.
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

/// 0x0080AB80: a file no longer than its header (CMP ESI,0x1C; JBE 0x0080ABEE) loads nothing, headed GFF V4.0 or
/// not; one byte more passes.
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

/// 0x0080AB80: a file that passes is loaded as it is (its root struct to LoadHeadPresetFile, 0x0080AC1B); nothing
/// past the first eight bytes is looked at, the platform and file type included.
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

/// `LoadHeadPreset` 0x0080AC50 picks the entry named by the value's whole part; each row's case is the rule, with
/// the exe's addresses.
#[test]
fn load_head_preset_picks_the_entry_by_the_values_whole_part() {
    let h = heads();
    let rows: [(&str, f32, &str); 20] = [
        (
            "cut under a truncating control word (0x0080ACCB, FISTP 0x0080ACE6), not rounded",
            1.7,
            "p1",
        ),
        ("cut, not rounded", 0.9, "p0"),
        ("cut, not rounded", 2.5, "p2"),
        ("a whole value inside the list picks that entry (0x0080AD1C)", 0.0, "p0"),
        ("a whole value inside the list picks that entry", 1.0, "p1"),
        ("a whole value inside the list picks that entry", 2.0, "p2"),
        (
            "a whole part at or past the count is the empty name (JNC 0x0080AD0E, s_default 0x0080AD21)",
            3.0,
            "",
        ),
        ("past the count", 3.9, ""),
        ("past the count", 100.0, ""),
        (
            "a negative whole part is compared unsigned (0x0080ACEA, 0x0080AD0E): the empty name, not entry 0",
            -1.0,
            "",
        ),
        ("a negative whole part, unsigned", -2.5, ""),
        (
            "between -1 and 0 the cut is 0: the first entry (0x0080ACE6)",
            -0.5,
            "p0",
        ),
        ("between -1 and 0", -0.999, "p0"),
        (
            "NaN stores the integer indefinite (FISTP 0x0080ACE6), whose low dword 0 picks the first",
            f32::NAN,
            "p0",
        ),
        (
            "infinity is out of the 64-bit integers: the indefinite",
            f32::INFINITY,
            "p0",
        ),
        (
            "infinity is out of the 64-bit integers: the indefinite",
            f32::NEG_INFINITY,
            "p0",
        ),
        ("past the 64-bit integers: the indefinite", 1.0e30, "p0"),
        ("past the 64-bit integers: the indefinite", -1.0e30, "p0"),
        (
            "only the low dword of the whole number is compared (0x0080ACEA): 2^32 is 0",
            4_294_967_296.0,
            "p0",
        ),
        ("-2^32 is 0xFFFFFFFF_00000000: low dword 0", -4_294_967_296.0, "p0"),
    ];
    for (case, value, want) in rows {
        assert_eq!(load_head_preset(value, &h), want, "{case}: {value}");
    }
    // An empty list gives the empty name whatever the value (0x0080ACF2).
    for v in [0.0, 1.0, -0.5, f32::NAN] {
        assert_eq!(load_head_preset(v, &[]), "");
    }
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

/// The movie's values: every slider written as moved to -0.75.
fn all_written(sliders: &[Slider]) -> std::collections::HashMap<String, String> {
    (0..sliders.len())
        .map(|at| (slider_value_path(at), "-0.75".to_string()))
        .collect()
}

/// 0x007C130E: the build's setters with a beard put 0 into each of the thirteen mouth, cheek, chin and jaw sliders
/// (the weight of 0 kept, 0 shown, the movie's value let go) and into no other.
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
            assert!(!written.contains_key(&slider_value_path(at)), "slider {:#x}", s.id);
        } else {
            assert_eq!(*s, built_slider(s.id));
            assert_eq!(written.get(&slider_value_path(at)).map(String::as_str), Some("-0.75"));
        }
    }
}

/// 0x007C12F5, 0x007C1316 and 0x00802BF7: the building byte keeps the build's own setters from queueing another
/// head, so the head stands made from the sliders as the build left them: no zeroed slider is in the list, and the
/// moved sliders read again are that list.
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

/// 0x007C130E: with no beard the build's setters are not called: no slider and no written value changes, and the
/// head stands made from the moved sliders as they were.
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
    written.insert(slider_value_path(BEARD_ZEROED.len()), "0.3".to_string());
    assert_ne!(moved(&sliders, &written), made);
}

/// The morph config's lists a build reads: the beards and the three make-up colour lists, each its own entries.
fn recipe_lists(kind: &str) -> &'static [String] {
    use std::sync::OnceLock;
    static LISTS: OnceLock<Vec<(&'static str, Vec<String>)>> = OnceLock::new();
    let lists = LISTS.get_or_init(|| {
        let of = |names: &[&str]| names.iter().map(ToString::to_string).collect::<Vec<_>>();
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

/// The table at 0x00809A81: mesh 1 for the two UEM_ targets, 2 for the two ULM_, 0 for the rest; the target set to
/// 0 with keep false gives its weight back to that base.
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

/// `QueueMorphUpdate` (0x00802BF0, 0x00802C1E on): once a head is built (the create command started, +4), a setter
/// asks for a new one. The head stands made from [`moved`]'s list, and a slider moved after it makes that list
/// differ.
#[test]
fn queue_morph_update_a_move_after_the_build_asks_for_a_new_head() {
    let sliders = vec![built_slider(0), built_slider(4)];
    let mut written = std::collections::HashMap::new();
    let made = moved(&sliders, &written);
    assert!(made.is_empty());
    written.insert(slider_value_path(1), "-0.2".to_string());
    let now = moved(&sliders, &written);
    assert_ne!(now, made);
    assert_eq!(now, vec![(4, -0.2)]);
}

/// `QueueMorphUpdate` (0x00802BF0): while a create command for the same hero waits unstarted, a setter queues
/// nothing (0x00802C18), so several moves give one head, made from where all the sliders stand when it is built:
/// [`moved`] reads each slider's last value, once.
#[test]
fn queue_morph_update_folds_moves_before_the_build_into_one_head() {
    let sliders = vec![built_slider(0), built_slider(4)];
    let mut written = std::collections::HashMap::new();
    written.insert(slider_value_path(0), "0.2".to_string());
    written.insert(slider_value_path(1), "0.3".to_string());
    written.insert(slider_value_path(0), "-0.4".to_string());
    assert_eq!(moved(&sliders, &written), vec![(0, -0.4), (4, 0.3)]);
}

#[test]
fn moved_uses_canonical_slider_paths_in_slider_order() {
    let sliders: Vec<_> = (0..12).map(built_slider).collect();
    let written = [
        ("GUICharGen.AppearanceSliders.10.Value", "0.8"),
        ("GUICharGen.AppearanceSliders.01.Value", "0.7"),
        ("GUICharGen.AppearanceSliders.2.Value", "-0.2"),
    ]
    .into_iter()
    .map(|(path, value)| (path.to_owned(), value.to_owned()))
    .collect();

    assert_eq!(moved(&sliders, &written), [(2, -0.2), (10, 0.8)]);
    assert_eq!(
        slider_value_path(usize::MAX),
        format!("GUICharGen.AppearanceSliders.{}.Value", usize::MAX)
    );
}

/// A config for the read-back: each list's entries named by a prefix and their place, the hairs `h_a`, `h_b`,
/// `h_a`, `h_a` of cuts 0, 0, 2, 3, and the tattoos `t` twice.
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
        Self(sliders(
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

/// `ReadSlidersFromRecipe` (0x00805F20, 0x00805F6F on): a pair slider reads back as its positive target's weight
/// less its negative one's, the targets found without case (`FindMorphTarget` 0x007FF570), an absent one 0; Cheek
/// Shallow / Full (0xD) has only its positive target, and so does Cheek Width (0xF) (0x00806574, 0x00806621): their
/// one target's weight, nothing taken from it.
#[test]
fn read_sliders_from_recipe_pairs() {
    let models = vec![
        ("uh_mth_14A_0".to_owned(), 0.5),
        ("UH_MTH_05a_0".to_owned(), 0.2),
        ("UH_CHK_07a_0".to_owned(), 0.4),
        ("UH_NOS_02a_0".to_owned(), 0.3),
        ("UH_CHK_04a_0".to_owned(), 0.6),
        // 0xB's target: nothing of it leaks into 0xD or 0xF.
        ("UH_CHK_01a_0".to_owned(), 0.9),
    ];
    let read = read_back(0, &models);
    let of = |id: u8| read.iter().find(|(i, _)| *i == id).map(|(_, w)| *w);
    assert_eq!(of(0xF), Some(0.6));
    assert!(near(of(0).unwrap(), 0.3));
    assert_eq!(of(0xD), Some(0.4));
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

/// `ReadSlidersFromRecipe` (0x00807500, 0x00807639, `GetHeroRaceGenderIndex` 0x007FDCF0): the hairs, cuts and
/// beards read are the hero's race and gender's own lists.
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
/// target weighs more than 0.001, 0 for none; 0.001 itself is not more. It walks as many shapes as
/// `GetNoseShapeCount` (0x00806CB0, 0x00806CF6) gives the race and gender: an elf man's fifth is read, a woman's
/// list stops at four.
#[test]
fn read_sliders_from_recipe_nose_shape() {
    let nose = |rg: u8, models: &[(&str, f32)]| {
        let models: Vec<(String, f32)> = models.iter().map(|(n, w)| ((*n).to_owned(), *w)).collect();
        read_back(rg, &models)
            .into_iter()
            .find(|(id, _)| *id == 0x1E)
            .map(|(_, v)| v)
    };
    assert_eq!(nose(0, &[]), Some(0.0));
    assert_eq!(nose(0, &[("UH_CHM_01a_0", 0.5)]), Some(3.0));
    assert_eq!(nose(0, &[("UH_CHM_04a_0", 0.001), ("UH_CHM_06a_0", 0.002)]), Some(6.0));
    assert_eq!(nose(4, &[("UH_CEM_01a_0", 0.5)]), Some(5.0));
    assert_eq!(nose(1, &[("UH_CHF_03a_0", 0.5)]), Some(4.0));
    assert_eq!(nose(1, &[("UH_CHM_01a_0", 0.5)]), Some(0.0));
}

/// `ReadSlidersFromRecipe` (0x00805F20): each colour is its tint's place in its list (`GetListIndex` 0x007FFB70),
/// the blush's (tint 5) in `skin_colors` (config +0x1A0, 0x0080785C) as the skin's; a tint not in the list reads 0.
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

/// `ReadSlidersFromRecipe` (0x00807785, 0x00807647): the skin is FaceM1's `mml_tDiffuse` texture's place in
/// `skins`, 0 with no such texture; the beard is part 3's place in the hero's `beards`.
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

/// `ReadSlidersFromRecipe` (0x008074C7 to 0x00807633): the hair is the first of the hero's hairs whose name is part
/// 2 and whose cut is 1 + the first of HairM1's `g_vFacialHairWeights` components 4 to 7 above 0 (0 for none); 0
/// where none is both (0x00807539 to 0x00807639): a hair named in the list but of another cut, or not named at all,
/// reads 0, the value the editor's reset left.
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
    assert_eq!(hair("h_b", &[[0.0; 4], [0.0, 0.5, 0.0, 0.0]]), Some(0.0));
    assert_eq!(hair("h_z", &[]), Some(0.0));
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

/// `ReadSlidersFromRecipe` (0x008071F4 to 0x008072C0): the eyebrows are the first of FaceM1's
/// `g_vFacialHairWeights` components 0 to 3 above [`RECIPE_COMPONENT_SET`], [`NO_EYEBROWS`] for none.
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

/// `ReadSlidersFromRecipe` (0x008072D0 to 0x008073B0): the stubble is FaceM1's `g_vFacialHairWeights` components 4
/// to 7 above [`RECIPE_COMPONENT_SET`] as bits 0 to 3.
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

/// `ReadSlidersFromRecipe` (0x00806ED3 to 0x008070B4): with an `mml_tTattooMask` texture the tattoo is the last
/// entry of the hero's list with that mask and the first of `mml_vTattooParameters`' components 0 to 3 above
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
