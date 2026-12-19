use super::tint::{
    TINT_BLUE_DIFFUSE, TINT_BLUE_SPECULAR, TINT_DIFFUSE_OPACITY, TINT_GREEN_DIFFUSE, TINT_GREEN_SPECULAR,
};
use super::{MODEL_KIND_H, MODEL_KIND_P, MODEL_KIND_S, MODEL_KIND_W};
use super::{TINT_BLOCK_DEFAULT, TintColours, copy_other_colors, copy_skin_color};

/// The tint files `CAppearance::SetupHeadParts` (0x006BFCD0) loads, each the file's colours as `TintFile::Load`
/// (0x00749600) read them, `None` where the appearance's row names no file or the file did not load
/// (`GetFileNameFromGdaRow` 0x00748860 gives the row's cell 0xABA37EA1 of the table; `LoadFromGdaRowAndMerge`
/// 0x007499B0 and `LoadFromGdaRow` 0x007498F0 leave the block as it was for an empty name, 0x00749A27 and 0x0074994B).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HeadTintFiles {
    /// The appearance's +0x20 in table 0x58 (`LoadBodyTint` 0x00749B80).
    pub body: Option<TintColours>,
    /// The appearance's +0x1C in table 0x55 (`LoadSkinTint` 0x00749B40), a row above 0 alone (its `JLE` at 0x00749B47).
    pub skin: Option<TintColours>,
    /// The appearance's +0x30 in table 0x53 (`LoadEyeTint` 0x00749BA0).
    pub eyes: Option<TintColours>,
    /// The appearance's +0x2C in table 0x54 (`LoadHairTint` 0x00749BC0).
    pub hair: Option<TintColours>,
    /// The appearance's +0x28 in table 0x56 (`LoadTattooTint` 0x00749B60).
    pub tattoo: Option<TintColours>,
}

/// The mesh node `CAppearance::SetupHeadParts` (0x006BFCD0) gives a whole model's body tint (the wide string at
/// 0x00B106B0, pushed at 0x006BFDAE).
pub const BODY_MESH_NODE: &str = "mesh1";

/// `CAppearance::HeadPartName` (0x00748160): the mesh node of a head part, 0 to 5 (`s_headPartNames` 0x00C36DE0, filled
/// by 0x00AD20C0 from the wide strings at 0x00B1BC88, 0x00B1BC78, 0x00B1BC68, 0x00B1BC58, 0x00B1BC48 and 0x00B1BC34).
pub const HEAD_PART_NAMES: [&str; 6] = ["FaceM1", "EyesM1", "HairM1", "BeardM1", "NeckM1", "LashesM1"];

/// The head parts [`setup_head_parts`] names, their places in [`HEAD_PART_NAMES`] (the bytes pushed before each
/// `HeadPartName` call: 0, 1, 2, 3 and 5; the neck, 4, is given no tint).
const HEAD_PART_FACE: usize = 0;
const HEAD_PART_EYES: usize = 1;
/// The parts that take the hair's block: the hair, the beard and the lashes (0x006C0103, 0x006C0133 and 0x006C015D; in
/// a body of parts 0x006C032B, 0x006C035B and 0x006C0385).
const HEAD_PARTS_OF_HAIR: [usize; 3] = [2, 3, 5];

/// What `CAppearance::SetupHeadParts` (0x006BFCD0) writes on a model's mesh nodes' material instances, in call order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeadPartsSetup {
    /// Each `AnimBase::SetTintMask` (0x00A5D210, the holder's slot 0x10) call that names a file: the mesh node of that
    /// name takes the file as its `mml_tTintMask` (0x00A5D27E), a model without the node taking nothing (0x00A5D255).
    pub masks: Vec<(&'static str, String)>,
    /// Each call of the holder's slot 0x18 (0x00A5D070): the mesh nodes the name stands for
    /// ([`super::tint_mask_colour_nodes`]) take the block as their `mml_vTintMaskColours`, all ten vectors
    /// (`AnimBase::SetTintMaskColors` 0x00A604A0).
    pub colours: Vec<(&'static str, TintColours)>,
    /// For a body of parts, the block whose skin every body part's tint block takes (`ApplySkinTintToParts` 0x007494D0
    /// at 0x006C0245, [`copy_skin_color`] into each block `BodyModels` 0x0074B7E0 made) before the blocks go to the
    /// mesh nodes they name (`AnimBase::ApplyMaterialOverrides` 0x00A5DEC0, slot 0x14, at 0x006C0256). `None` for the
    /// other kinds, whose list is empty (the vector made at 0x006BFDA9 is handed over as it is, 0x006BFDEE and
    /// 0x006BFF3E).
    pub parts_skin: Option<TintColours>,
    /// Whether the function reached its tail (0x006C041B): the model is then scaled (`ApplyModelScale` 0x006A13C0,
    /// [`super::model_scale`]) and its head parts shown or hidden (`UpdateHeadPartVisibility` 0x006A6B90). Not where it
    /// left
    /// at 0x006BFEA5.
    pub built: bool,
}

/// `CAppearance::SetupHeadParts` (0x006BFCD0): the tints a creature's model is given once it is loaded, by its model
/// `kind` (`GetModelKind(0)` 0x007490D0, [`super::get_model_kind`]).
///
/// Three blocks are made first. The body's is the body tint file whole (`TintBlock::CopyColors` 0x007481A0 copies all
/// ten vectors) with the skin tint file's skin over it ([`copy_skin_color`]); the eyes' and the hair's are their files
/// as read. A file not there leaves its block as the constructor made it ([`TINT_BLOCK_DEFAULT`]).
///
/// - [`MODEL_KIND_S`] and [`MODEL_KIND_W`], one model: [`BODY_MESH_NODE`] takes the body tint mask `body_mask` (the
///   appearance's +0x10 row's cell 0xE7B466A0 of table 0x52, `GetBodyTintMaskFile` 0x00748790; empty for none) and the
///   body's block. A model without that node (`has_node`) ends the function there: the colours' call answers false for
///   a name it does not find (0x00A5D1E3, tested at 0x006BFE76), and the model is neither scaled nor are its head parts
///   shown or hidden.
/// - [`MODEL_KIND_H`], one model with a head of parts: [`BODY_MESH_NODE`] takes the mask and the body's block only
///   where the mask names a file (0x006BFF86).
/// - [`MODEL_KIND_P`], a body of parts: the body's block is the parts' skin ([`HeadPartsSetup::parts_skin`]).
/// - Any other kind is left as it is (the `JA` at 0x006BFDD5).
///
/// A head with a morph (`has_morph`, `GetHeadMorph` 0x0074A7C0 not null at 0x006BFFDC and 0x006C02A1) is
/// `ApplyHeadMorph`'s (0x006BD700) from there. One without has its parts tinted by name ([`HEAD_PART_NAMES`]): in a
/// body of parts the face takes the body's block (0x006C02F0); in a kind H it takes the tattoo mask `tattoo_mask` (the
/// appearance's byte +0x18 row's cell 0xE7B466A0 of table 0x51, `GetTattooMaskFile` 0x007486C0) and a block of the
/// tattoo tint file's other colours ([`copy_other_colors`]) only where the mask names a file (0x006C0057), and is else
/// left with its material's own. In both the eyes take the eyes' block and the hair, the beard and the lashes the
/// hair's.
///
/// Not here: the eyes' block is also kept in the appearance (+0x6C, with the byte +0x128 set, 0x006C00FE and
/// 0x006C010F), which nothing in Paragon reads; and the holder's slot 0x0C is called with 0 and an empty name
/// (0x006BFE14, 0x006BFF64, 0x006C027C), which by its arguments is `AnimBase::SetHeraldryMap` (0x00A60D50) and does
/// nothing for an empty name (0x00A60D8A).
pub fn setup_head_parts(
    kind: u32,
    has_morph: bool,
    files: &HeadTintFiles,
    body_mask: &str,
    tattoo_mask: &str,
    has_node: impl Fn(&str) -> bool,
) -> HeadPartsSetup {
    let mut body = files.body.unwrap_or(TINT_BLOCK_DEFAULT); // CALL 0x006BFD45
    if let Some(skin) = &files.skin {
        copy_skin_color(&mut body, skin); // CALL 0x006BFD54
    }
    let eyes = files.eyes.unwrap_or(TINT_BLOCK_DEFAULT); // CALL 0x006BFD8F
    let hair = files.hair.unwrap_or(TINT_BLOCK_DEFAULT); // CALL 0x006BFD9E
    let mut setup = HeadPartsSetup::default();
    match kind {
        MODEL_KIND_S | MODEL_KIND_W => {
            if !body_mask.is_empty() {
                setup.masks.push((BODY_MESH_NODE, body_mask.to_owned())); // CALL 0x006BFE55
            }
            if !has_node(BODY_MESH_NODE) {
                return setup;
            }
            setup.colours.push((BODY_MESH_NODE, body)); // CALL 0x006BFE72
        }
        MODEL_KIND_H => {
            if !body_mask.is_empty() {
                setup.masks.push((BODY_MESH_NODE, body_mask.to_owned())); // CALL 0x006BFFAF
                setup.colours.push((BODY_MESH_NODE, body)); // CALL 0x006BFFC8
            }
            if !has_morph {
                if !tattoo_mask.is_empty() {
                    let mut tattoo = TINT_BLOCK_DEFAULT;
                    if let Some(file) = &files.tattoo {
                        copy_other_colors(&mut tattoo, file); // CALL 0x006C007F
                    }
                    let face = HEAD_PART_NAMES[HEAD_PART_FACE];
                    setup.masks.push((face, tattoo_mask.to_owned())); // CALL 0x006C009B
                    setup.colours.push((face, tattoo)); // CALL 0x006C00B4
                }
                setup.colours.push((HEAD_PART_NAMES[HEAD_PART_EYES], eyes)); // CALL 0x006C00F1
                setup
                    .colours
                    .extend(HEAD_PARTS_OF_HAIR.map(|part| (HEAD_PART_NAMES[part], hair)));
            }
        }
        MODEL_KIND_P => {
            setup.parts_skin = Some(body); // CALL 0x006C0245
            if !has_morph {
                setup.colours.push((HEAD_PART_NAMES[HEAD_PART_FACE], body)); // CALL 0x006C02F0
                setup.colours.push((HEAD_PART_NAMES[HEAD_PART_EYES], eyes)); // CALL 0x006C0319
                setup
                    .colours
                    .extend(HEAD_PARTS_OF_HAIR.map(|part| (HEAD_PART_NAMES[part], hair)));
            }
        }
        _ => return setup,
    }
    setup.built = true;
    setup
}

/// `CCCreature::ApplyHeadMorph` (0x006BD700): the tint blocks a head morph writes onto the head parts' mesh nodes
/// (`AnimBase::AddModelByName` 0x00A5D070 -> `AnimBase::SetTintMaskColors` 0x00A604A0), in call order.
///
/// Twelve blocks start from `TintBlock::TintBlock` (0x00748280, [`TINT_BLOCK_DEFAULT`]: zero opacities, white colours)
/// and each slot whose morph entry names a readable `.tnt` file (`CAppearance::LoadTint` 0x00749600) loads `files[i]`:
/// - `CAppearance::CopySkinColor` (0x007488F0, [`copy_skin_color`]) copies block 0's skin (opacity alphas and alpha
///   channel diffuse/specular) into blocks 1, 2 and 3;
/// - block 1 takes block 4's green channel (`diffuseG`, `specularG`, `diffuseOpacity.y`, eye shadow) and block 5's
///   blue channel (`diffuseB`, `specularB`, `diffuseOpacity.z`, blush);
/// - if the morph's `FaceM1` node holds a `Vector4Array` `mml_vTintMaskColours` (`Morph::NodeInfo::FindVector4ArrayParameter`
///   0x00569090), `face_opacity` (`values[0].xyz`) overwrites `blocks[1].diffuseOpacity.xyz` while keeping the copied
///   skin opacity in `w`;
/// - the six `AddModelByName` calls run in vanilla's order: `FaceM1` (block 1), `EyesM1` (block 2), `HairM1`, `BeardM1`,
///   and `LashesM1` (block 3), then `NeckM1` (block 0).
///
/// The other calls inside 0x006BD700 are carried by their own helpers: tattoo channels 6..=9 (`ApplyTattooTintParameters`
/// 0x006AB170, [`super::apply_tattoo_tint_parameters`]), facial hair slots 10..=11 (`ApplyFacialHairColor` 0x006A0FA0,
/// [`super::apply_facial_hair_color`]), and neck-to-body skin propagation (`CCCreature::CopyNeckTintToBody` 0x006B7400,
/// [`super::takes_morph_skin`]).
pub fn apply_head_morph(
    files: [Option<TintColours>; 12],
    face_opacity: Option<[f32; 3]>,
) -> Vec<(&'static str, TintColours)> {
    let mut blocks = files.map(|file| file.unwrap_or(TINT_BLOCK_DEFAULT));
    let skin = blocks[0];
    for slot in [1, 2, 3] {
        copy_skin_color(&mut blocks[slot], &skin);
    }
    blocks[1][TINT_GREEN_DIFFUSE] = blocks[4][TINT_GREEN_DIFFUSE];
    blocks[1][TINT_GREEN_SPECULAR] = blocks[4][TINT_GREEN_SPECULAR];
    blocks[1][TINT_DIFFUSE_OPACITY][1] = blocks[4][TINT_DIFFUSE_OPACITY][1];
    blocks[1][TINT_BLUE_DIFFUSE] = blocks[5][TINT_BLUE_DIFFUSE];
    blocks[1][TINT_BLUE_SPECULAR] = blocks[5][TINT_BLUE_SPECULAR];
    blocks[1][TINT_DIFFUSE_OPACITY][2] = blocks[5][TINT_DIFFUSE_OPACITY][2];
    if let Some([r, g, b]) = face_opacity {
        blocks[1][TINT_DIFFUSE_OPACITY][0] = r;
        blocks[1][TINT_DIFFUSE_OPACITY][1] = g;
        blocks[1][TINT_DIFFUSE_OPACITY][2] = b;
    }
    vec![
        (HEAD_PART_NAMES[HEAD_PART_FACE], blocks[1]),
        (HEAD_PART_NAMES[HEAD_PART_EYES], blocks[2]),
        (HEAD_PART_NAMES[HEAD_PARTS_OF_HAIR[0]], blocks[3]),
        (HEAD_PART_NAMES[HEAD_PARTS_OF_HAIR[1]], blocks[3]),
        (HEAD_PART_NAMES[HEAD_PARTS_OF_HAIR[2]], blocks[3]),
        (HEAD_PART_NAMES[NECK_PART], blocks[0]),
    ]
}

/// Whether a mesh node is the neck piece's: apr_base's Neck_Model (HED_DCPa, the decapitation stump, its texture a gore
/// cap and a bloodied band) is loaded with every humanoid head, and the engine hides its NeckM1..NeckM9 nodes after
/// each head build (0x006A6B90: flag 0x400 on each head part's <part>M1..M9 node, the neck's set while CAppearance+0x5D
/// is 0; lib-agent-2, 2026-10-18). Decapitation (animation event 28, 0x006AAC20, which sets +0x5D and shows the stump
/// in place of the face, eyes, hair, beard, lashes and helmet, 0x006A6CA5) is [`update_head_part_visibility`].
pub fn is_stump(node: &str) -> bool {
    node.strip_prefix("NeckM")
        .or_else(|| node.strip_prefix("neckm"))
        .is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']))
}

/// The neck's place in [`HEAD_PART_NAMES`], the part shown when the creature is headless and hidden when it is not (the
/// compares with 4 at 0x006A6CA7 and 0x006A6CB5).
const NECK_PART: usize = 4;
/// The node number a head part's walk stops before (the loop's `CMP ESI, 0xa` at 0x006A6CE8).
const PART_NODE_LIMIT: u8 = 10;
/// The helmet's node: `FindEquipmentPartNode` (0x006A1090) for slot 5 (pushed at 0x006A6D32),
/// `CAppearance::EquipmentPartName` 0x00748120 over `s_equipmentPartNames` 0x00C36D18 (filled by 0x00AD1FF0 from the
/// wide string at 0x00B1BBBC).
pub const HELMET_NODE: &str = "HelmetM1";

/// `CAppearance::UpdateHeadPartVisibility` (0x006A6B90): which of a model's head nodes are hidden (the node's flag
/// 0x400) for a creature `headless` or not (the appearance's byte +0x5D at 1, read at 0x006A6BF5 and compared at
/// 0x006A6C9C).
///
/// Each head part, 0 to 5 ([`HEAD_PART_NAMES`], `CAppearance::HeadPartName` 0x00748160), names its nodes by its name
/// cut of its last character with 1 to 9 after it (`Left` 0x004C30F0 at 0x006A6C5E, the number put after it at
/// 0x006A6C72), the walk of a part ending at the first number the model lacks (0x006A6C9A). Headless, every part's
/// nodes are hidden but the neck's, which are shown (0x006A6CAE, 0x006A6CC3); not, the neck's alone are hidden
/// (0x006A6CBC). Then the helmet ([`HELMET_NODE`]) is hidden when headless and shown when not (0x006A6D4F, 0x006A6D56).
///
/// `set(node, hidden)` gives the model's node of that name the flag, answering whether the model has the node (the
/// model's lookup, its node tree's slot 0x70 at 0x006A6C94); the exe syncs the node only where its flag changed
/// (0x006A6CCD).
pub fn update_head_part_visibility(headless: bool, mut set: impl FnMut(&str, bool) -> bool) {
    // All head part names fit in the longest name's byte length.
    let mut name_bytes = [0; "LashesM1".len()];
    for (part, name) in HEAD_PART_NAMES.iter().enumerate() {
        let node = &mut name_bytes[..name.len()];
        node.copy_from_slice(name.as_bytes());
        let last = node.len() - 1;
        for number in 1..PART_NODE_LIMIT {
            node[last] = b'0' + number;
            let node_name = std::str::from_utf8(node).expect("head part names are ASCII");
            if !set(node_name, (part == NECK_PART) != headless) {
                break;
            }
        }
    }
    set(HELMET_NODE, headless);
}

/// `CCCreature::OnDecapitateEvent` (0x006AAC20), the animation event 28 (`CCCreature::OnAnimationEvent` 0x006C0BF0's
/// case 0x1C): the creature's appearance is made headless (its byte +0x5D set to 1 at 0x006AAC26,
/// [`crate::game::combat::CreatureData::decapitated`]), then its model's head parts are shown or hidden by that byte
/// ([`update_head_part_visibility`], the CALL at 0x006AAC3E over the model its slot 0x60 gives); `set` is that call's,
/// the model's node lookup. The event is a creature's: an object that is not one is left alone. The exe answers true
/// (0x006AAC46).
pub fn on_decapitate_event(
    world: &mut crate::world::World,
    creature: u32,
    set: impl FnMut(&str, bool) -> bool,
) -> bool {
    let Some(c) = world.creature_mut(creature) else {
        return true;
    };
    c.decapitated = true;
    update_head_part_visibility(c.decapitated, set);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::character::TINT_BLOCK_DEFAULT_COLOUR;

    fn distinct_block(base: f32) -> TintColours {
        std::array::from_fn(|i| {
            let v = base + i as f32;
            [v, v + 0.25, v + 0.5, v + 0.75]
        })
    }

    /// `CCCreature::ApplyHeadMorph` (0x006BD700): an empty blush slot (slot 5) keeps `TintBlock::TintBlock`'s
    /// (0x00748280) default white `(1, 1, 1, 1)` on the blue channel while `FaceM1`'s `mml_vTintMaskColours[0].xyz`
    /// supplies the blue opacity (e.g. Rica Brosca `df_bdc210cr_rica`: empty blush slot + blue opacity 0.31),
    /// preserving block 0's skin opacity in `diffuseOpacity.w`.
    #[test]
    fn apply_head_morph_empty_blush_slot_keeps_white_with_face_opacity() {
        let mut files = [None; 12];
        let mut skin = TINT_BLOCK_DEFAULT;
        skin[0] = [0.0, 0.0, 0.0, 0.95];
        skin[1] = [0.0, 0.0, 0.0, 0.85];
        skin[8] = [0.82, 0.68, 0.58, 1.0];
        skin[9] = [0.30, 0.24, 0.20, 1.0];
        files[0] = Some(skin);

        let result = apply_head_morph(files, Some([0.4, 0.2, 0.31]));
        let (node, face) = result[0];
        assert_eq!(node, "FaceM1");
        assert_eq!(face[0], [0.4, 0.2, 0.31, 0.95]);
        assert_eq!(face[1][3], 0.85);
        assert_eq!(face[6], TINT_BLOCK_DEFAULT_COLOUR);
        assert_eq!(face[7], TINT_BLOCK_DEFAULT_COLOUR);
        assert_eq!(face[8], skin[8]);
        assert_eq!(face[9], skin[9]);
    }

    /// `CCCreature::ApplyHeadMorph` (0x006BD700): copies skin from block 0 into blocks 1, 2 and 3, copies eye shadow
    /// (slot 4 green) and blush (slot 5 blue) into block 1, preserves slot opacities when `face_opacity` is `None`,
    /// and emits the six head parts in vanilla's `AddModelByName` (0x00A5D070) call order.
    #[test]
    fn apply_head_morph_copies_skin_and_makeup_channels_in_vanilla_order() {
        let mut files = [None; 12];
        for (i, slot) in files.iter_mut().enumerate().take(6) {
            *slot = Some(distinct_block((i as f32 + 1.0) * 100.0));
        }

        let without_face_opacity = apply_head_morph(files, None);
        let names: Vec<&str> = without_face_opacity.iter().map(|(name, _)| *name).collect();
        assert_eq!(names, ["FaceM1", "EyesM1", "HairM1", "BeardM1", "LashesM1", "NeckM1"]);

        let skin = files[0].unwrap();
        let lip = files[1].unwrap();
        let eyes = files[2].unwrap();
        let hair = files[3].unwrap();
        let shadow = files[4].unwrap();
        let blush = files[5].unwrap();

        let face = without_face_opacity[0].1;
        // Red (lip) stays from slot 1; green from slot 4; blue from slot 5; alpha (skin) from slot 0.
        assert_eq!(face[0], [lip[0][0], shadow[0][1], blush[0][2], skin[0][3]]);
        assert_eq!(face[1], [lip[1][0], lip[1][1], lip[1][2], skin[1][3]]);
        assert_eq!(face[2], lip[2]);
        assert_eq!(face[3], lip[3]);
        assert_eq!(face[4], shadow[4]);
        assert_eq!(face[5], shadow[5]);
        assert_eq!(face[6], blush[6]);
        assert_eq!(face[7], blush[7]);
        assert_eq!(face[8], skin[8]);
        assert_eq!(face[9], skin[9]);

        // Eyes (block 2) and Hair/Beard/Lashes (block 3) receive skin from block 0 without mutating other channels.
        let eyes_out = without_face_opacity[1].1;
        assert_eq!(eyes_out[0], [eyes[0][0], eyes[0][1], eyes[0][2], skin[0][3]]);
        assert_eq!(eyes_out[1], [eyes[1][0], eyes[1][1], eyes[1][2], skin[1][3]]);
        assert_eq!(eyes_out[2..8], eyes[2..8]);
        assert_eq!(eyes_out[8], skin[8]);
        assert_eq!(eyes_out[9], skin[9]);

        let hair_out = without_face_opacity[2].1;
        assert_eq!(hair_out[0], [hair[0][0], hair[0][1], hair[0][2], skin[0][3]]);
        assert_eq!(hair_out[1], [hair[1][0], hair[1][1], hair[1][2], skin[1][3]]);
        assert_eq!(hair_out[2..8], hair[2..8]);
        assert_eq!(hair_out[8], skin[8]);
        assert_eq!(hair_out[9], skin[9]);
        assert_eq!(without_face_opacity[3].1, hair_out);
        assert_eq!(without_face_opacity[4].1, hair_out);
        assert_eq!(without_face_opacity[5].1, skin);

        // When `face_opacity` is present, it overrides `diffuseOpacity.xyz` on FaceM1 only, preserving `w`.
        let with_face_opacity = apply_head_morph(files, Some([0.11, 0.22, 0.33]));
        assert_eq!(with_face_opacity[0].1[0], [0.11, 0.22, 0.33, skin[0][3]]);
        assert_eq!(with_face_opacity[0].1[1..], face[1..]);
        assert_eq!(with_face_opacity[1..], without_face_opacity[1..]);
    }
}
