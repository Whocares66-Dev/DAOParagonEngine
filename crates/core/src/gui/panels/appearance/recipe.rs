//! Editor reset and final recipe edits for head presets.

use super::presets::{
    Edit, FACE_NODE, FACIAL_HAIR_COLOUR, FACIAL_HAIR_WEIGHTS, Lists, PresetHead, entry_of, material_vectors,
};
use super::tattoos::{RACIAL_ELF, TATTOO_PARAMETERS, TATTOO_TINT_SLOTS, set_tattoo_color};

/// The targets a beard takes out of the head (0x00809980, with the beard's part set): the jaw and chin shapes.
pub(super) const BEARDLESS: [&str; 18] = [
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

/// The facial hair colour the reset gives (`ResetMorphEditor` 0x00808040: the floats at 0x00B26070, 0x00B26074 and
/// 0x00AF88AC, then 1, made a vector at 0x00808445).
pub(super) const RESET_FACIAL_HAIR_COLOUR: [f32; 4] = [0.08, 0.04, 0.05, 1.0];
/// The vectors of [`TATTOO_PARAMETERS`] the reset sets to (1, 1, 1, 1): 1 to 4 (0x00808243, 0x008082C4, 0x00808346,
/// 0x008083C7).
const RESET_TATTOO_VECTORS: std::ops::RangeInclusive<usize> = 1..=4;
/// The component of [`FACIAL_HAIR_WEIGHTS`] the reset sets to 0 (`PUSH 0x4` at 0x008084B0): the stubble's first.
pub(super) const RESET_FACIAL_HAIR_COMPONENT: i32 = 4;

/// `GUI::GUIPaperdoll::ResetMorphEditor` (0x00808040): what the editor's reset leaves in a new recipe (`HeadPreset`,
/// made at 0x008080A7 in place of the old, 6 parts and 12 tints), as edits made only where the preset file loaded after
/// it (`file`, what it alone composes; none for no preset) has no value, the file's own standing. The host parses the
/// file first and makes these edits on it, where the exe resets first and loads over the reset (`LoadHeadPresetFile`
/// 0x00809F50: a tint only where the file's is not empty, its material values and vectors pushed after the reset's
/// without a look for one already there), so a material value counts as the file's where the file's parameter reaches
/// its vector:
/// - the tattoo colour, `SetTattooColor(0)` (0x0080812D, core's [`set_tattoo_color`] over `tattoo_colors`) into each of
///   [`TATTOO_TINT_SLOTS`];
/// - FaceM1's [`TATTOO_PARAMETERS`] vectors [`RESET_TATTOO_VECTORS`] (1, 1, 1, 1) and [`FACIAL_HAIR_COLOUR`]'s vector 0
///   [`RESET_FACIAL_HAIR_COLOUR`] (`SetMorphMaterialVector` 0x00802AB0);
/// - [`FACIAL_HAIR_WEIGHTS`]' component [`RESET_FACIAL_HAIR_COMPONENT`] 0 (`SetMorphMaterialFloat` 0x008029A0 at
///   0x008084C9).
///
/// The three base targets set to 0 with add (`SetMorphTargetWeight` 0x00807D10 at 0x0080815C, 0x00808198, 0x008081D4)
/// are pushed at 0 and erased again, the weight within 0.001 of 0 (0x00807EB3 to 0x00807EEC): the recipe holds none of
/// them. The sliders' store (+0x1F8, 200 bytes cleared, the intensities +0x21C, +0x2B4, +0x2BC and +0x288 made 1, the
/// eyebrows +0x28C and their colour +0x294 made -1) is read back from the recipe after the load
/// (`ReadSlidersFromRecipe` 0x00805F20, core's [`sliders`](super::sliders())); the building byte (+0xD8) set around the colour keeps it
/// from queueing a head, which the host makes once the load is done.
///
/// Left: a file that itself names the stubble's component [`RESET_FACIAL_HAIR_COMPONENT`] has in the exe two entries of
/// it, the reset's 0 first, and the read-back finds the first (`FindMorphMaterialParam` 0x007FF760, the stubble's bits
/// at 0x0080731B): the Stubble slider's bit 0 reads clear whatever the file says. Here the file's value is read. That
/// is the read-back's rule (0x00805F20, [`sliders`](super::sliders())) over a recipe holding both entries, which the host's parsed
/// preset, one value to an index, cannot hold.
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
        file.and_then(|m| material_vectors(m.face_vectors, parameter))
            .map_or(0, <[_]>::len)
    };
    let tattoo_vectors = vectors(TATTOO_PARAMETERS);
    for k in RESET_TATTOO_VECTORS {
        if tattoo_vectors <= k {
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

/// The weight a beard's excluded target must exceed, either way, to be taken out (`BuildMorphRecipe` 0x00809980 at
/// 0x00809C1E: the float 0.001 compared with `GetMorphTargetWeight`).
pub(super) const BEARD_TARGET_THRESHOLD: f32 = 0.001;

/// What each make-up colour setter writes: its colour list, the tint slot, the `mml_vTintMaskColours` component and the
/// slider whose stored intensity goes into it: `SetBlushColor` 0x00805AE0 (tint 5, component 2 at 0x00805B4B, intensity
/// slider 0x2F, the float at +0x2B4), `SetEyeShadowColor` (tint 4, component 1, slider 9, +0x21C) and `SetLipColor`
/// 0x00805D00 (tint 1, component 0, slider 0x31, +0x2BC). The slider ids are the ones
/// `GUIPaperdoll::BuildSliderEntries` 0x0080ADA0 makes (0x2F blush, 9 eye shadow, 0x31 lip).
const MAKEUP_SETTERS: [(&str, u32, i32, u8); 3] = [
    ("blush_makeup_colors", 5, 2, 0x2F),
    ("eyes_makeup_colors", 4, 1, 9),
    ("lip_makeup_colors", 1, 0, 0x31),
];

/// Whether a beard takes an excluded target out of the head, by the weight it holds (`BuildMorphRecipe` 0x00809980,
/// 0x00809C1E).
pub(super) fn beard_takes_out(held: f32) -> bool {
    held.abs() > BEARD_TARGET_THRESHOLD
}

/// The recipe's beard part's slot: the parts list's entry 3 (`BuildMorphRecipe` 0x00809980 at 0x00809AFF: +0x54 is 3
/// entries of 0x1C; `SetBeard` 0x008055C0 writes it, `PUSH 0x3` at 0x0080564D).
pub(super) const BEARD_PART: u32 = 3;

/// The components of [`FACIAL_HAIR_WEIGHTS`] the stubble is (`SetStubble` 0x00803F60: bit n of the value into component
/// n + 4, n 0 to 3, 0x00804005 and 0x0080409D).
const STUBBLE_COMPONENTS: std::ops::Range<i32> = 4..8;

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

/// `GUI::GUIPaperdoll::BuildMorphRecipe` (0x00809980), after `ApplySliderValues` (0x00808510, core's
/// [`apply_slider_values`](super::apply_slider_values), called first at 0x008099BC with keep true): what the build takes out of and puts in the
/// recipe it hands on.
///
/// - With a beard part in the recipe (`beard_part`, its part [`BEARD_PART`], not empty: the length at +0x14 tested at
///   0x00809B0C), each target of [`BEARDLESS`] whose weight in the recipe (`held`, `GetMorphTargetWeight` 0x007FF610:
///   found by name without case, 0 for none) is above [`BEARD_TARGET_THRESHOLD`] either way ([`beard_takes_out`],
///   0x00809C1E) is set to 0 through `SetSliderTargetWeight` (0x00807F10, keep false: its mesh's base target,
///   [`slider_base_of`](super::slider_base_of), takes its weight back; the mesh arguments 0, 1, 2 of the table at 0x00809A81 are the targets'
///   `UHM_`, `UEM_`, `ULM_` prefixes). These are the first list given back, in [`BEARDLESS`]' order. The thirteen
///   slider setters before them (0x00809B1D to 0x00809BB9, [`BEARD_ZEROED`](super::sliders::BEARD_ZEROED)) only store the slider, which
///   [`command_create_morph_execute`](super::command_create_morph_execute) keeps.
/// - A man (`GetGender` 0x006A3650 is 1, 0x00809C80) has his make-up set to none: `SetBlushColor` 0x00805AE0,
///   `SetEyeShadowColor` 0x00804D40 and `SetLipColor` 0x00805D00 with 0 ([`MAKEUP_SETTERS`]); a woman has her beard
///   part set to the `beards` list's first entry (`SetBeard` 0x008055C0 with 0: "" where the list is empty).
/// - A woman, or a man whose racial type (`GetRacialType` 0x006A7D90) is an elf's ([`RACIAL_ELF`], the 2 compared at
///   0x00809CB1), has the stubble set to none (`SetStubble` 0x00803F60 with 0: each of [`STUBBLE_COMPONENTS`] made 0).
///
/// The second list given back is those setters' edits, in the order they are made. The setters' stores into the sliders
/// (+0x1F8 + 4 * id) hold sliders the race and gender has none of ([`sliders`](super::sliders()) builds the make-up for a woman only, the
/// beard and stubble for a man, the stubble for no elf), and their queued update is held back by the building byte
/// ([`command_create_morph_execute`](super::command_create_morph_execute)). `lists` is the morph config's lists for the race and gender, `intensity` a
/// slider's stored value (none where the editor has no such slider).
///
/// Left: the copy of the editor's recipe into the caller's (0x00809CDA to 0x00809D16), the host editing its one parsed
/// preset in place; the unused local vector (0x00809AC9, 0x00809D2D); and the empty default read for a parts list
/// shorter than four (0x00809B07), which `ResetMorphEditor` 0x00808040 rules out by sizing the parts to six
/// (0x008080C4).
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

/// A make-up colour's mask component: the intensity the editor holds when the tint is not empty, else 0
/// (`SetBlushColor` 0x00805AE0 at 0x00805B4B, `SetEyeShadowColor`, `SetLipColor` 0x00805D00).
pub fn makeup_strength(colour: &str, intensity: Option<f32>) -> f32 {
    if colour.is_empty() {
        0.0
    } else {
        intensity.unwrap_or(1.0)
    }
}
