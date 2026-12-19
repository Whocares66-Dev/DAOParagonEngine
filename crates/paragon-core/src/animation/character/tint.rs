use super::HELMET_NODE;

/// A tint block's colour where no tint file filled it: `TintBlock::TintBlock` (0x00748280) sets the eight colours from
/// +0x3C to +0xAC to (1, 1, 1, 1) (0x007482EC on), and `CCCreature::ApplyHeadMorph` (0x006BD700) loads a slot's `.tnt`
/// only where the morph names one (`TintFile::Load` 0x00749600), so an unnamed slot keeps it.
pub const TINT_BLOCK_DEFAULT_COLOUR: [f32; 4] = [1.0; 4];

/// The head morph's facial-hair meshes and the tint slot whose block colours each (`CCCreature::ApplyHeadMorph`
/// 0x006BD700: the face's part with block 10 at 0x006BDAF3, the hair's with block 11 at 0x006BDB7C), node names in
/// lower case.
pub const FACIAL_HAIR_SLOTS: [(&str, usize); 2] = [("facem1", 10), ("hairm1", 11)];

/// `ApplyFacialHairColor` (0x006A0FA0): the value the mesh's material takes as `g_vFacialHairColour`, its tint block's
/// vector at +0x4C copied whole (0x006A103F, or set as a new parameter at 0x006A106F where the material has none). That
/// vector is the block's file's label 14000 (`TintFile::Load` 0x00749600 reads 0x36B0 into +0x4C), `file_colour` here;
/// a slot with no file keeps [`TINT_BLOCK_DEFAULT_COLOUR`]. The morph's own value on the material is replaced either
/// way.
pub fn apply_facial_hair_color(file_colour: Option<[f32; 4]>) -> [f32; 4] {
    file_colour.unwrap_or(TINT_BLOCK_DEFAULT_COLOUR)
}

/// The tint-file labels behind the four tint block vectors `ApplyTattooTintParameters` (0x006AB170) reads, in the order
/// it writes them: the block's +0x4C, +0x5C, +0x6C and +0x3C, which `TintFile::Load` (0x00749600) fills from 0x36B0,
/// 0x36B1, 0x36B2 and 0x36B6 (0x00749709, 0x0074973C, 0x0074976F, 0x007497AA).
pub const TATTOO_TINT_LABELS: [u32; 4] = [14000, 14001, 14002, 14006];

/// `ApplyTattooTintParameters` (0x006AB170): the face part's `mml_vTattooParameters` takes the tint block's +0x4C,
/// +0x5C, +0x6C and +0x3C as its elements 1, 2, 3 and 4, each copied whole (`VectorUA4f::VectorUA4f` 0x00933D70), and
/// each only where the array already holds that element (0x006AB21B to 0x006AB269: the count against 1 to 4); a part
/// without the parameter, or with it empty, is left as it is (0x006AB204, 0x006AB20B), and element 0, the channels'
/// intensities, is never touched. `block` is the block's four vectors in that order (the file's [`TATTOO_TINT_LABELS`];
/// [`TINT_BLOCK_DEFAULT_COLOUR`] each where the slot names no file).
pub fn apply_tattoo_tint_parameters(parameters: &mut [[f32; 4]], block: [[f32; 4]; 4]) {
    for (element, colour) in parameters.iter_mut().skip(1).zip(block) {
        *element = colour;
    }
}

/// The tint-file labels behind the four tint block values `CopyTintBlockToTintMaskColors` (0x006AB2A0) reads, in the
/// order it writes them: the alpha of the block's +0x1C and +0x2C (its floats at +0x28 and +0x38) and its +0x3C and
/// +0x7C, which `TintFile::Load` (0x00749600) fills from 0x36B8, 0x36B9, 0x36B6 and 0x36B7 (0x007496B9, 0x007496DE,
/// 0x007497AA, 0x00749877): the opacities and the tint mask's alpha channel's diffuse and specular colours, the skin's.
pub const TINT_MASK_SKIN_LABELS: [u32; 4] = [14008, 14009, 14006, 14007];

/// `CopyTintBlockToTintMaskColors` (0x006AB2A0): a part's `mml_vTintMaskColours` takes a tint block's skin, the tint
/// mask's alpha channel: element 0's alpha the block's float at +0x28 (0x006AB2C0), element 1's its float at +0x38
/// (0x006AB2E1), and elements 8 and 9 its +0x3C and +0x7C copied whole (`VectorUA4f::VectorUA4f` 0x00933D70 at
/// 0x006AB336, 0x006AB35F); each only where the array already holds that element (the count against 0, 1, 8 and 9:
/// 0x006AB2BC, 0x006AB2D9, 0x006AB30C, 0x006AB33B), and an array the part lacks is left as it is (0x006AB2AB). The rest
/// of the array, the red, green and blue channels' colours and the opacities' other components, is the part's own.
/// `block` is the four values in that order, each the whole vector of the file's label ([`TINT_MASK_SKIN_LABELS`]), of
/// which the first two give their alpha alone. `CCCreature::CopyNeckTintToBody` (0x006B7400) calls it for the head
/// morph's skin on the chest's, gloves' and boots' nodes ([`takes_morph_skin`]).
pub fn copy_tint_block_to_tint_mask_colors(colours: &mut [[f32; 4]], block: [[f32; 4]; 4]) {
    let [diffuse_opacity, specular_opacity, alpha_diffuse, alpha_specular] = block;
    if let Some(element) = colours.get_mut(0) {
        element[3] = diffuse_opacity[3];
    }
    if let Some(element) = colours.get_mut(1) {
        element[3] = specular_opacity[3];
    }
    if let Some(element) = colours.get_mut(8) {
        *element = alpha_diffuse;
    }
    if let Some(element) = colours.get_mut(9) {
        *element = alpha_specular;
    }
}

/// The mesh nodes a model's chest slot is drawn by, in the order the exe tries them: `<chest>` is the first of these
/// the model has (`s_chestNodeNames`, three 28-byte names; ApplyMaterialOverrides 0x00A5DEC0, RemoveEquipmentPart, MML
/// 0x006B7400).
pub const CHEST_NODES: [&str; 3] = ["ArmorM1", "RobeM1", "ClothesM1"];

/// `FindEquipmentPartNode` (0x006A1090): the model's node an appearance slot names (`CAppearance::EquipmentPartName`
/// 0x00748120's table, made at 0x00AD1FF0: 0 `<chest>`, the first of [`CHEST_NODES`] the model has; the others, the
/// hands' 3 `<main_weapon>` and 4 `<offhand_weapon>` among them, their node of that name). ApplyMaterialOverrides
/// (0x00A5DEC0) tints that mesh alone. `None` past the table or where the model has no such node (nothing tinted).
pub fn tinted_node(slot: usize, has_node: impl Fn(&str) -> bool) -> Option<&'static str> {
    match slot {
        0 => CHEST_NODES.into_iter().find(|n| has_node(n)),
        1 => Some("GlovesM1").filter(|n| has_node(n)),
        2 => Some("BootsM1").filter(|n| has_node(n)),
        3 => Some("<main_weapon>").filter(|n| has_node(n)),
        4 => Some("<offhand_weapon>").filter(|n| has_node(n)),
        5 => Some(HELMET_NODE).filter(|n| has_node(n)),
        6 => Some("CloakM1").filter(|n| has_node(n)),
        _ => None,
    }
}

/// A tint block's ten colours in the order `AnimBase::SetTintMaskColors` (0x00A604A0) hands them to a mesh node's
/// `mml_vTintMaskColours`: the block's +0x1C, +0x2C, +0x4C, +0x8C, +0x5C, +0x9C, +0x6C, +0xAC, +0x3C and +0x7C (its
/// pushes from 0x00A604F3 to 0x00A60579), which `TintFile::Load` (0x00749600) fills from the labels 14008, 14009,
/// 14000, 14003, 14001, 14004, 14002, 14005, 14006 and 14007: the two opacities, then the diffuse and the specular
/// colour of the tint mask's red, green, blue and alpha channels.
pub type TintColours = [[f32; 4]; 10];

/// The block `TintBlock::TintBlock` (0x00748280) makes: (0, 0, 0, 0) at +0x1C and +0x2C, the opacities, and
/// [`TINT_BLOCK_DEFAULT_COLOUR`] in the eight colours.
pub const TINT_BLOCK_DEFAULT: TintColours = {
    let mut block = [TINT_BLOCK_DEFAULT_COLOUR; 10];
    block[TINT_DIFFUSE_OPACITY] = [0.0; 4];
    block[TINT_SPECULAR_OPACITY] = [0.0; 4];
    block
};

/// The places in [`TintColours`] of a block's +0x1C and +0x2C, the diffuse and the specular opacity.
pub(super) const TINT_DIFFUSE_OPACITY: usize = 0;
const TINT_SPECULAR_OPACITY: usize = 1;
/// The places in [`TintColours`] of a block's +0x5C, +0x9C, +0x6C and +0xAC: the green and blue channels' diffuse and
/// specular colours (`CCCreature::ApplyHeadMorph` 0x006BD700 copies green from block 4 and blue from block 5 into
/// block 1).
pub(super) const TINT_GREEN_DIFFUSE: usize = 4;
pub(super) const TINT_GREEN_SPECULAR: usize = 5;
pub(super) const TINT_BLUE_DIFFUSE: usize = 6;
pub(super) const TINT_BLUE_SPECULAR: usize = 7;
/// The places in [`TintColours`] of a block's +0x3C and +0x7C, the tint mask's alpha channel's diffuse and specular
/// colour: the skin's.
const TINT_ALPHA_DIFFUSE: usize = 8;
const TINT_ALPHA_SPECULAR: usize = 9;
/// The places in [`TintColours`] of a block's +0x4C, +0x8C, +0x5C, +0x9C, +0x6C and +0xAC: the red, green and blue
/// channels' colours.
const TINT_CHANNEL_COLOURS: std::ops::Range<usize> = 2..8;

/// `TintBlock::CopySkinColor` (0x007488F0): `dst` takes `src`'s skin, the tint mask's alpha channel: the floats at
/// +0x28 and +0x38 (the opacities' alpha, 0x007488F5 and 0x00748903) and the vectors at +0x3C and +0x7C whole
/// (0x0074890D, 0x00748919). The rest of `dst` stays.
pub fn copy_skin_color(dst: &mut TintColours, src: &TintColours) {
    dst[TINT_DIFFUSE_OPACITY][3] = src[TINT_DIFFUSE_OPACITY][3];
    dst[TINT_SPECULAR_OPACITY][3] = src[TINT_SPECULAR_OPACITY][3];
    dst[TINT_ALPHA_DIFFUSE] = src[TINT_ALPHA_DIFFUSE];
    dst[TINT_ALPHA_SPECULAR] = src[TINT_ALPHA_SPECULAR];
}

/// `TintBlock::CopyOtherColors` (0x00748930): `dst` takes all of `src` that is not its skin ([`copy_skin_color`]): the
/// opacities' first three floats (+0x1C to +0x24 and +0x2C to +0x34, 0x00748935 to 0x00748962) and the red, green and
/// blue channels' six colours whole (0x00748965 to 0x007489B3).
pub fn copy_other_colors(dst: &mut TintColours, src: &TintColours) {
    for opacity in [TINT_DIFFUSE_OPACITY, TINT_SPECULAR_OPACITY] {
        dst[opacity][..3].copy_from_slice(&src[opacity][..3]);
    }
    dst[TINT_CHANNEL_COLOURS].copy_from_slice(&src[TINT_CHANNEL_COLOURS]);
}

/// The end of a mesh node's name that makes it the first of a numbered run for [`tint_mask_colour_nodes`]: the global
/// string at 0x00C4C29C, its length at 0x00C4C360. Its characters are not in the function's code; they are taken to be
/// "M1" from what the code does with the name: it cuts the name to its length less the suffix's plus one (0x00A5D100 to
/// 0x00A5D11A) and puts the number after it, which gives the head parts' nodes ([`super::HEAD_PART_NAMES`]) their "FaceM1",
/// "FaceM2" only for a suffix of two characters.
const NUMBERED_MESH_SUFFIX: &str = "M1";

/// The mesh nodes a name stands for when the holder's slot 0x18 (0x00A5D070) gives it a tint block's colours. A name
/// ending in [`NUMBERED_MESH_SUFFIX`] is the first of a run: the name less its last character with 1, 2, 3 and so on
/// after it (`ECString::Left` 0x004C30F0, then the number appended, 0x004C3700), each node the model has, up to the
/// first it lacks (0x00A5D141, 0x00A5D1AA). Any other name is that node alone, or none where the model lacks it
/// (0x00A5D1D1). `has_node` is whether the model has a node of that name.
pub fn tint_mask_colour_nodes(name: &str, has_node: impl Fn(&str) -> bool) -> Vec<String> {
    if !name.ends_with(NUMBERED_MESH_SUFFIX) {
        return has_node(name).then(|| name.to_owned()).into_iter().collect();
    }
    let stem = &name[..name.len() - 1];
    (1u32..)
        .map(|number| format!("{stem}{number}"))
        .take_while(|node| has_node(node))
        .collect()
}

/// m2da_base's number of the tint override table.
pub const TINT_OVERRIDE: i32 = 87;
/// m2da_base's number of the material types table.
pub use crate::game::items::MATERIAL_TYPES;

/// `TintFile::LoadMaterialTypeTint` (0x00749AE0): the tint file an item's material type gives its slot, `file` being
/// a table's TintFile cell for a row. None for row 0 (0x00749AE4), else the cell of the row of materialtypes
/// ([`MATERIAL_TYPES`], pushed at 0x00749AF2), whatever its sign; none where the cell is empty
/// (`LoadFromGdaRowAndMerge` 0x007499B0 at 0x00749A17).
pub fn load_material_type_tint(row: i32, file: impl Fn(i32, i32) -> Option<String>) -> Option<String> {
    slot_tint_file(MATERIAL_TYPES, row, file)
}

/// `TintFile::LoadTintOverride` (0x00749B10): the tint file an item's tint override gives its slot, `file` being a
/// table's TintFile cell for a row. None for row 0 (0x00749B14), else the cell of the row of tint_override
/// ([`TINT_OVERRIDE`], pushed at 0x00749B22), whatever its sign; none where the cell is empty
/// (`LoadFromGdaRowAndMerge` 0x007499B0 at 0x00749A17).
pub fn load_tint_override(row: i32, file: impl Fn(i32, i32) -> Option<String>) -> Option<String> {
    slot_tint_file(TINT_OVERRIDE, row, file)
}

fn slot_tint_file(table: i32, row: i32, file: impl FnOnce(i32, i32) -> Option<String>) -> Option<String> {
    (row != 0).then(|| file(table, row)).flatten().filter(|f| !f.is_empty())
}

/// `CAppearance::LoadSlotTints` (0x00749BE0): the tint file a slot's item is coloured with. The material's
/// ([`load_material_type_tint`]) first, then the override's ([`load_tint_override`]) over it;
/// both copy all of the colours (`TintBlock::CopyColors` 0x007481A0), so the override's file, where it has one, is the
/// one used. Cailan's armour is `tint_override_kcc`'s.
pub fn load_slot_tints(material: i32, tint_override: i32, file: impl Fn(i32, i32) -> Option<String>) -> Option<String> {
    load_tint_override(tint_override, &file).or_else(|| load_material_type_tint(material, &file))
}

/// The appearance slots `CCCreature::CopyNeckTintToBody` (0x006B7400) walks, 0 to 2 (the byte's `< 3` at 0x006B750C):
/// the chest, the gloves and the boots (`CAppearance::EquipmentPartName` 0x00748120).
const NECK_TINT_SLOTS: usize = 3;

/// `CCCreature::CopyNeckTintToBody` (0x006B7400): whether a mesh node takes the head morph's skin. The exe walks the
/// slots below [`NECK_TINT_SLOTS`], finds each one's node in the model (`FindEquipmentPartNode` 0x006A1090: the chest's
/// the first of [`CHEST_NODES`] the model has, [`tinted_node`]), and copies the skin into that node's
/// `mml_vTintMaskColours` ([`copy_tint_block_to_tint_mask_colors`] 0x006AB2A0, at 0x006B747E on the instance's own
/// array, or at 0x006B74D3 on a copy of the material's, set on the instance at 0x006B74F0); a slot the model has no
/// node for is skipped (0x006B745C), and so is a material without the parameter (0x006B74AF). `has_node` is whether the
/// model has a node of that name.
pub fn takes_morph_skin(node: &str, has_node: impl Fn(&str) -> bool) -> bool {
    (0..NECK_TINT_SLOTS).any(|slot| tinted_node(slot, &has_node).is_some_and(|n| n.eq_ignore_ascii_case(node)))
}
