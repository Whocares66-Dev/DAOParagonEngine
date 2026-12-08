//! Racial and origin tattoo lists, masks, intensities, and tints.

use super::presets::{Edit, FACE_NODE, trunc_index};

/// One entry of the paperdoll's tattoo list (`GUIPaperdoll::TattooEntry`, 0x007FEC70): a mask texture and the component
/// of FaceM1's `mml_vTattooParameters` that carries its intensity (+0x1C).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TattooEntry {
    pub mask: String,
    pub component: i32,
}

/// The racial type of an elf, a dwarf and a human as `CCCreature::GetRacialType` answers (DAOLib dev/CHARGEN.md).
pub(super) const RACIAL_DWARF: i32 = 1;
pub(super) const RACIAL_ELF: i32 = 2;
pub(super) const RACIAL_HUMAN: i32 = 3;

/// The paperdoll's tattoo list for a hero (`GUIPaperdoll::BuildTattooList`, 0x00804390, built as a preset loads): entry
/// 0 is none (an empty mask, component 0), then the masks the hero's race and background wear, each one entry per
/// component 0 to 3 [C, in the exe's order]:
/// - a human, and an elf of any background but the Dalish (1), take `UH_PCT_H01_0T` and `UH_PCT_H02_0T`;
/// - an elf of background 1 (Dalish) or 6 takes `UH_TAT_ED1_0T` (components 2, 3, 0, 1 in that order), then `ED2`,
///   `ED3`, `ED4` (0 to 3);
/// - a dwarf of background 5 or 6 takes `UH_PCT_DN1_0T`; of background 2 or 6, `UH_PMT_001_0T` (component 3 alone) then
///   `UH_PCT_DC1_0T`;
/// - a hero of no such race and background, with no entry past the first, takes the config's `tattoos` (0x00804B48:
///   each name, components 0 to 3).
///
/// The Tattoo slider runs to this list's count less 0.999 (0x0080ADA0, 0x007FF970), so it is the elf's 17 or the
/// human's 9, not the config's count for everyone.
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

/// Whether the hero is given the first tattoo as its preset loads (`LoadHeadPresetFile`, 0x00809F50: the race rule at
/// its end, calling `SetTattoo(1.0)`, 0x008039B0; DAOLib dev/CHARGEN.md, "The preset's load"): a Dalish elf
/// (background 1) and a dwarf commoner (background 2) wear their people's mark until the player takes it off, which is
/// what the dwarf commoner's prompt asks about.
pub fn default_tattoo(racial_type: i32, background: i32) -> bool {
    (background == 1 && racial_type == RACIAL_ELF) || (background == 2 && racial_type == RACIAL_DWARF)
}

/// The Tattoo slider's value at and above which a tattoo is worn, for its intensity (the float at 0x00B24D80 that
/// `SetTattooIntensity` compares with +0x280 at 0x00803CB7).
pub(super) const TATTOO_WORN_THRESHOLD: f32 = 1e-6;

/// The component of the tattoo list's default entry (`DAT_00C3955C` + 0x1C, the entry `SetTattooIntensity` takes for a
/// place past the list's end, 0x00803D2F), a static zero-filled.
pub(super) const TATTOO_DEFAULT_COMPONENT: i32 = 0;

/// `GUI::GUIPaperdoll::SetTattooIntensity` (0x00803C80): the intensity, kept by the caller (+0x288 at 0x00803CAB), goes
/// to the component of FaceM1's [`TATTOO_PARAMETERS`] (`SetMorphMaterialFloat` 0x008029A0 at 0x00803D77) of the tattoo
/// the Tattoo slider's value (`tattoo`, +0x280) stands at, and a head update is queued (`QueueMorphUpdate` 0x00802BF0)
/// -- only where the value is not below [`TATTOO_WORN_THRESHOLD`] (`TEST AH,0x41` at 0x00803CBF: equal or unordered
/// goes on) and the list has an entry (0x00803CD0, 0x00803CE1); else none (nothing written, nothing queued).
///
/// The place is the value cut to a whole number, not rounded (the control word's rounding bits set to truncate,
/// 0x00803CFC, for the `FISTP` at 0x00803D0B), its low dword (0x00803D0F) compared with the list's count unsigned
/// (`JNC` 0x00803D26): past the end it is the default entry's [`TATTOO_DEFAULT_COMPONENT`].
pub fn set_tattoo_intensity(tattoo: f32, tattoos: &[TattooEntry]) -> Option<i32> {
    if tattoo < TATTOO_WORN_THRESHOLD || tattoos.is_empty() {
        return None;
    }
    Some(
        tattoos
            .get(trunc_index(tattoo))
            .map_or(TATTOO_DEFAULT_COMPONENT, |e| e.component),
    )
}

/// The Tattoo slider's value the editor's reset leaves (+0x280, in the 200 bytes from +0x1F8 `ResetMorphEditor`
/// 0x00808040 clears), which a preset's load moves the tattoo from.
pub const RESET_TATTOO: f32 = 0.0;
/// The tattoo intensity the editor's reset leaves (+0x288 made 1 by `ResetMorphEditor` 0x00808040), which a preset's
/// load gives its tattoo.
pub const RESET_TATTOO_INTENSITY: f32 = 1.0;
/// The Tattoo slider's value a preset's load gives a hero [`default_tattoo`] marks: the list's entry 1
/// (`SetTattoo(1.0)`, the `FLD1` before the call at 0x0080AAF7).
pub const DEFAULT_TATTOO: f32 = 1.0;

/// The tattoo list's entry at a Tattoo slider's value, as `SetTattoo` (0x008039B0) and `SetTattooIntensity` pick it:
/// the value cut to a whole number (the control word's rounding bits set to truncate, 0x00803A3C, for the `FISTP` at
/// 0x00803A4B), its low dword compared with the list's count unsigned (`JNC` 0x00803A66): a negative value or one past
/// the end gives the default entry (`DAT_00C3955C`, a static zero-filled: no mask, component 0).
fn tattoo_at(value: f32, tattoos: &[TattooEntry]) -> (&str, i32) {
    tattoos
        .get(trunc_index(value))
        .map_or(("", TATTOO_DEFAULT_COMPONENT), |e| (e.mask.as_str(), e.component))
}

/// `GUI::GUIPaperdoll::SetTattoo` (0x008039B0): the Tattoo slider moved from `was` (+0x280) to `value`, with the tattoo
/// intensity `intensity` (+0x288), as edits to the recipe. With an empty tattoo list (0x00803A06, 0x00803A13) the value
/// is only kept and nothing is edited. Else, in the exe's order:
/// - the old tattoo's component of FaceM1's [`TATTOO_PARAMETERS`] set to 0 (`SetMorphMaterialFloat` 0x008029A0 at
///   0x00803AB9);
/// - the value kept (0x00803AF2) and the new tattoo's mask made FaceM1's [`TATTOO_MASK`] (`SetMorphTexture` 0x00802870
///   at 0x00803B72), the empty name for none;
/// - where that mask is not empty (its length, +0x14 of the entry, at 0x00803BE5), the new tattoo's component set to
///   the intensity (0x00803C34).
///
/// Each tattoo is the list's entry at its value as [`tattoo_at`] picks it. The caller keeps the value and then queues a
/// head update (`QueueMorphUpdate` 0x00802BF0 at 0x00803C60) where the list has an entry; the token the paperdoll's
/// +0x154 holds, `value != 0` (its slot 0x54, 0x008039FC), is `Paperdoll.HasTattoo`, read from the slider (interface
/// tree).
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

/// The tint slots the tattoo colour fills (`GUIPaperdoll::SetTattooColor`, 0x00804F60: its entry of `tattoo_colors`
/// into four slots, +0xA8, +0xC4, +0xE0 and +0xFC of the recipe's tints, 0x1C each): 6 to 9. (DAOLib dev/CHARGEN.md
/// says three, 6 to 8; the code writes four.)
pub const TATTOO_TINT_SLOTS: [u32; 4] = [6, 7, 8, 9];

/// `GUI::GUIPaperdoll::SetTattooColor` (0x00804F60): the tint the TattooColor slider's value (`value`, kept by the
/// caller at +0x284, 0x00804F7F) picks from `tattoo_colors` (`CharGenMorphConfig`'s list at +0x210), which goes into
/// each of [`TATTOO_TINT_SLOTS`] (`wstring::operator=` 0x004C2AB0 at 0x0080501C, 0x008050A8, 0x00805134, 0x008051C0)
/// before a head update is queued (`QueueMorphUpdate` 0x00802BF0 at 0x008051C7).
///
/// The place is the value cut to a whole number, not rounded (the control word's rounding bits set to truncate,
/// 0x00804F72, for the `FISTP` at 0x00804F89), its low dword (0x00804F8D) compared with the list's count unsigned
/// (`JNC` 0x00804FC6): a negative value or one past the end, or an empty list (0x00804FAA), gives the empty name
/// (`ECDynArray<ECString>::s_default`, 0x00804FD9).
pub fn set_tattoo_color(value: f32, colors: &[String]) -> &str {
    colors.get(trunc_index(value)).map_or("", String::as_str)
}

pub(super) const TATTOO_MASK: &str = "mml_tTattooMask";
pub const TATTOO_PARAMETERS: &str = "mml_vTattooParameters";
