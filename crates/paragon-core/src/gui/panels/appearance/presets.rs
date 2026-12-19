//! Head preset selection, validation, and recipe data.

/// What `FISTP qword` gives for a value outside the 64-bit integers or NaN, the integer indefinite (0x0080ACE6), whose
/// low dword `LoadHeadPreset` keeps (0x0080ACEA) is 0.
const FISTP_INDEFINITE: i64 = i64::MIN;

/// Truncate `value` toward zero into 64 bits (`FISTP qword`, falling back to `FISTP_INDEFINITE`) and take the low
/// 32 bits as a `usize` index.
pub(super) fn trunc_index(value: f32) -> usize {
    let cut = value.trunc();
    // The f32 range of i64: [-2^63, 2^63); outside it, or NaN, the integer indefinite.
    let whole = if cut >= i64::MIN as f32 && cut < -(i64::MIN as f32) {
        cut as i64
    } else {
        FISTP_INDEFINITE
    };
    whole as u32 as usize
}

/// `GUI::GUIPaperdoll::LoadHeadPreset` (0x0080AC50): the head preset's name the Preset slider's value (`preset`, kept
/// at +0x298 at 0x0080ACA8) picks from the hero's race and gender's `heads` (`CharGenMorphConfig`'s list at
/// `GetHeroRaceGenderIndex` + 1, 0x0080ACD4). The value is cut to a whole number, not rounded (the control word's
/// rounding bits set to truncate, 0x0080ACCB, for the `FISTP` at 0x0080ACE6), its low dword taken (0x0080ACEA) and
/// compared with the list's count unsigned (`JNC` 0x0080AD0E): a negative value or one past the end, or an empty list
/// (0x0080ACF2), gives the empty name (`ECDynArray<ECString>::s_default`, 0x0080AD21).
///
/// The rest of the load is the host's, in the exe's order: the editor reset (`ResetMorphEditor` 0x00808040), the preset
/// loaded by that name (`LoadHeadPresetByName` 0x0080AB80), the sliders read back (`ReadSlidersFromRecipe` 0x00805F20)
/// and their own targets taken out (`KeepNonSliderTargets` 0x0080AB30), then with `refresh` the head queued
/// (`QueueMorphUpdate` 0x00802BF0) when `queue` is set, else built at once (`BuildAndApplyHeadMorph(1)` 0x00809D50).
/// Before the reset, with `refresh` and not `queue`, the paper creature's model object has its slot 0xCC called
/// (0x0080AC99), and last the paperdoll's object at +0x2D0, where there is one, its slot 1 (0x0080AD6A); neither class
/// is read.
pub(super) fn load_head_preset(preset: f32, heads: &[String]) -> &str {
    heads.get(trunc_index(preset)).map_or("", String::as_str)
}

/// A head preset file's first four bytes, `GFF ` (the dword compared at 0x0080ABF3).
pub(super) const HEAD_PRESET_MAGIC: [u8; 4] = 0x2046_4647u32.to_le_bytes();
/// A head preset file's next four bytes, its version `V4.0` (the dword compared at 0x0080ABFB).
pub(super) const HEAD_PRESET_VERSION: [u8; 4] = 0x302E_3456u32.to_le_bytes();
/// The size a head preset file must be longer than (`CMP ESI,0x1C; JBE` at 0x0080ABEE).
pub(super) const HEAD_PRESET_HEADER_SIZE: usize = 0x1C;

/// `GUI::GUIPaperdoll::LoadHeadPresetByName` (0x0080AB80): the file found by the preset's name (`Resources::Find`
/// 0x004D5BA0; `file` none where it is not found) is loaded (`LoadHeadPresetFile(root, true)` 0x00809F50, from the
/// file's root struct) only if it has data (0x0080ABEC), is longer than its header (0x0080ABF1) and is headed `GFF
/// V4.0` (0x0080ABF9, 0x0080AC02); any other leaves the editor as it was. The file given back is the one to load.
pub fn load_head_preset_by_name(file: Option<&[u8]>) -> Option<&[u8]> {
    file.filter(|data| {
        data.len() > HEAD_PRESET_HEADER_SIZE && data[0..4] == HEAD_PRESET_MAGIC && data[4..8] == HEAD_PRESET_VERSION
    })
}

/// The morph config's lists for the hero's race and gender, by kind (`heads`, `hairs`, `beards`, `skins`, ...): the
/// host binds its config (paragon-assets's `MorphConfig::list`) to the race and gender; a kind the config has no list of is
/// empty.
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

/// One thing the editor's reset and a preset's load put in the recipe that the preset file may not say: a tint by its
/// slot, a component of a node's material vector parameter (`index / 4` the vector), or a node's texture. The host
/// applies it to its parsed preset.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// A part's model by its slot (0 face, 1 eyes, 2 hair, 3 beard, 4 neck, 5 lashes; "" for none).
    Part(u32, String),
    Tint(u32, String),
    Value(&'static str, &'static str, i32, f32),
    Texture(&'static str, &'static str, String),
}

/// The head's material node the editor's material values go to.
pub(super) const FACE_NODE: &str = "FaceM1";
/// FaceM1's facial hair colour, a vector parameter.
pub(super) const FACIAL_HAIR_COLOUR: &str = "g_vFacialHairColour";
/// FaceM1's facial hair weights: components 0 to 3 the eyebrows, 4 to 7 the stubble.
pub(super) const FACIAL_HAIR_WEIGHTS: &str = "g_vFacialHairWeights";

/// A list's entry at a slider's value, "" past its end. The paperdoll's list setters index their list by the value cut
/// toward zero, never rounded (`unsigned index = value`, the `FISTP qword` under chop mode whose low dword is kept:
/// `SetEyeColor` 0x00804C60, `SetHair` 0x008052C0 and the rest of 0x00803DC0..0x00805D00), by [`trunc_index`]: 1.6
/// is entry 1, a value above -1 and below 0 is entry 0, and -1 or under is an index past any list's end.
pub fn entry_of(list: &[String], at: f32) -> String {
    list.get(trunc_index(at)).cloned().unwrap_or_default()
}

/// The first material parameter with this name, using the editor's case-insensitive lookup.
pub(super) fn material_vectors<'a>(vectors: &'a [(String, Vec<[f32; 4]>)], parameter: &str) -> Option<&'a [[f32; 4]]> {
    vectors
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(parameter))
        .map(|(_, value)| value.as_slice())
}

/// The head preset a race and gender is offered at a value of the Preset slider (the config's `heads`, the first
/// `HM_CPS_P01.mop`; core's [`load_head_preset`], 0x0080AC50, takes the entry at the slider's value cut to a whole
/// number, none past the list's end or below 0). The slider's setter is `SetHeadPreset` (0x0080AD80:
/// `LoadHeadPreset(value, true, true)`), its getter `GetHeadPreset` (0x007FDBF0: the value at +0x298); the file is
/// taken as `LoadHeadPresetByName` (0x0080AB80) does: found by name, and used only if it is a `GFF V4.0` file of more
/// than 0x1C bytes (core's [`load_head_preset_by_name`]; any other leaves no preset).
pub fn preset(lists: &Lists, at: f32) -> Option<String> {
    let name = load_head_preset(at, lists("heads"));
    (!name.is_empty()).then(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The paperdoll's list setters (`SetHair` 0x008052C0, `SetEyeColor` 0x00804C60) cut the slider's value toward
    /// zero for the list's index: a value with a fraction of a half or more stays on its entry, a value between -1 and
    /// 0 is the first entry, and a value past the end, or -1 and under (an unsigned index past any list), is no entry.
    #[test]
    fn entry_of_cuts_the_sliders_value_toward_zero() {
        let list = ["a".to_owned(), "b".to_owned(), "c".to_owned()];
        for (at, entry) in [
            (0.0, "a"),
            (0.999, "a"),
            (1.5, "b"),
            (1.6, "b"),
            (2.999, "c"),
            (-0.6, "a"),
            (3.0, ""),
            (-1.0, ""),
            (-2.5, ""),
            (f32::NAN, "a"),
        ] {
            assert_eq!(entry_of(&list, at), entry, "{at}");
        }
        assert_eq!(entry_of(&[], 0.0), "");
    }
}
