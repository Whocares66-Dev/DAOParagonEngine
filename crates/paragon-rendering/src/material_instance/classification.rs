//! Material categories and their object and mesh flags.

/// The material categories by name, each with its bit, in the order `Graphics::ParseMaterialCategory` (0x004F6660)
/// compares a name with them (the wide strings it pushes, 0xAE7D94 for transparent through 0xAE7E58 for LowLOD, and the
/// bits its returns load in EDX:EAX).
pub const MATERIAL_CATEGORIES: [(&str, u64); 38] = [
    ("transparent", 1 << 0),
    ("additive", 1 << 1),
    ("opaque", 1 << 2),
    ("punchthrough", 1 << 3),
    ("debug", 1 << 4),
    ("primitive", 1 << 5),
    ("emitter", 1 << 6),
    ("vista", 1 << 7),
    ("Occluder", 1 << 8),
    ("terrain", 1 << 9),
    ("character", 1 << 10),
    ("shadowreceiver", 1 << 11),
    ("cloth", 1 << 12),
    ("speedtree", 1 << 13),
    ("static1", 1 << 14),
    ("static2", 1 << 15),
    ("static3", 1 << 16),
    ("static0", 1 << 17),
    ("eye", 1 << 18),
    ("hair", 1 << 19),
    ("weapon", 1 << 20),
    ("sky", 1 << 21),
    ("tooloverlay", 1 << 22),
    ("3dgui", 1 << 23),
    ("face", 1 << 24),
    ("closeup", 1 << 25),
    ("2dgui", 1 << 26),
    ("distortion", 1 << 27),
    ("prop", 1 << 28),
    ("emittergroup", 1 << 29),
    ("MultipassHair", 1 << 30),
    ("Black", 1 << 31),
    ("distortion_diffuse", 1 << 32),
    ("emittersplat", 1 << 33),
    ("water", 1 << 34),
    ("transparent_body", 1 << 35),
    ("StaticBlendFlat", 1 << 36),
    ("LowLOD", 1 << 37),
];

/// `Graphics::ParseMaterialCategory` (0x004F6660): the bit of the category a name gives, its case ignored
/// (`_wcsicmp`, which folds only A to Z), or 0 for a name that is none of [`MATERIAL_CATEGORIES`] (0x004F6A51).
pub fn parse_material_category(token: &str) -> u64 {
    MATERIAL_CATEGORIES
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(token))
        .map_or(0, |&(_, bit)| bit)
}

/// `Graphics::ParseMaterialCategories` (0x004F6B40): the categories a list names, the bits of its names or'd together.
/// The list is split at commas and spaces, empty names between them skipped (`wcstok` with ", ", 0x00AF0C98), and a
/// name that is no category adds nothing ([`parse_material_category`]).
///
/// Left: the exe reads only the list's first 0x1FF wide characters (its static buffer at 0xC30488, the CMP with 0x200
/// at 0x004F6B5F). No list reaches that: every caller but `MaterialSemantic::SetCategories` (0x004F6D60) passes one
/// name, and all 38 names in one list, each once with ", " between them, are 381 characters. The buffer and
/// `wcstok`'s shared state are the C build's storage; a borrowed `&str` is split here and nothing is kept.
pub fn parse_material_categories(list: &str) -> u64 {
    list.split([',', ' '])
        .filter(|token| !token.is_empty())
        .fold(0, |categories, token| categories | parse_material_category(token))
}

/// The object flag a terrain-category mesh gives its object (the `PUSH 0x400` at 0x0055A1E5).
pub const OBJECT_TERRAIN: u32 = 0x400;
/// The object flag a water-category mesh gives its object (the `PUSH 0x40000` at 0x0055A219).
pub const OBJECT_WATER: u32 = 0x4_0000;
/// The object flag a vista-category mesh gives its object (the `PUSH 0x800` at 0x0055A24D).
pub const OBJECT_VISTA: u32 = 0x800;
/// The object flag a character-category mesh gives its object (the `PUSH 0x100` at 0x0055A281; scene_object's
/// `FLAG_0X100`).
pub const OBJECT_CHARACTER: u32 = crate::scene_object::FLAG_0X100;
/// The object flag a prop-class mesh gives its object (the `PUSH 0x10000` at 0x0055A2D5): what makes its level meshes
/// lit as props (the light manager's `OWNER_PROP`).
pub const OBJECT_PROP: u32 = crate::lights::manager::OWNER_PROP;
/// The mesh node's own flag (its renderable's +0x24, the object's +0x1A4) a character-category mesh sets (the
/// `OR EAX, 0x4000` at 0x0055A296): lit as a moving object (the light manager's `LIT_AS_FIGURE`).
pub const NODE_CHARACTER: u32 = crate::lights::manager::LIT_AS_FIGURE;
/// The mesh node's flag a material with a "PSSM" semantic clears (the `AND EAX, 0xfffdffff` at 0x0055A329).
pub const NODE_NO_PSSM: u32 = 0x2_0000;
/// The semantic `CreateMaterialInstance` looks the instance's material up for (the wide string at 0x00AF7000).
pub const PSSM_SEMANTIC: &str = "PSSM";

/// Whether a material has the "PSSM" semantic `CreateMaterialInstance` (0x0055A050) asks for, among its semantics'
/// names: `MaterialObjectRef::FindSemantic` (0x004F27B0) hands [`PSSM_SEMANTIC`] to the material's
/// `Material::FindSemanticByName` (0x00503140), which compares each semantic's name with the case ignored
/// (`EqualsNoCase` 0x004C0A50).
pub fn has_pssm_semantic<'a>(semantics: impl IntoIterator<Item = &'a str>) -> bool {
    semantics
        .into_iter()
        .any(|name| name.eq_ignore_ascii_case(PSSM_SEMANTIC))
}

/// What a mesh node's new material instance makes of the node and its object ([`create_material_instance`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MeshInstanceFlags {
    /// The flags set on the node's object (its slot 0x9C).
    pub object: u32,
    /// The node's own flag word after.
    pub node: u32,
}

/// `GraphicsStructures::ObjectNodeMesh::CreateMaterialInstance` (0x0055A050): a mesh node given a new instance of its
/// material, whose semantic's categories (`MaterialObjectInstance::GetCategories` 0x004F2510, the semantic's +0x30; 0
/// for an instance with no semantic) give its object a flag each: terrain [`OBJECT_TERRAIN`], water [`OBJECT_WATER`],
/// vista [`OBJECT_VISTA`], character [`OBJECT_CHARACTER`] and prop [`OBJECT_PROP`], each category's bit parsed from its
/// name (`ParseMaterialCategory` 0x004F6660, `ParseMaterialCategories` 0x004F6B40). A character sets the node's
/// [`NODE_CHARACTER`] too, and a material that has a "PSSM" semantic (`has_pssm`, `MaterialObjectRef::FindSemantic`
/// 0x004F27B0, the name compared with its case ignored by `Material::FindSemanticByName` 0x00503140) clears the node's
/// [`NODE_NO_PSSM`]. `node` is the node's flag word before.
///
/// Left: the instance the node had, released first (0x0055A08F), and an instance not made (no material object even
/// the default's, 0x0055A0A5), which change no flag: the caller holds one material object per node. The function-static
/// guards (0x00C31B88) only cache the parsed bits. A changed node word is handed to Umbra (`SyncUmbraProperties`
/// 0x0053AD40, 0x0055A2A3 and 0x0055A338), which Paragon has none of.
pub fn create_material_instance(categories: u64, has_pssm: bool, node: u32) -> MeshInstanceFlags {
    let mut flags = MeshInstanceFlags { object: 0, node };
    // In the exe's order: the first three names by `ParseMaterialCategory`, the last two as lists of one name.
    for (category, object) in [
        (parse_material_category("terrain"), OBJECT_TERRAIN),
        (parse_material_category("water"), OBJECT_WATER),
        (parse_material_category("vista"), OBJECT_VISTA),
        (parse_material_categories("character"), OBJECT_CHARACTER),
        (parse_material_categories("prop"), OBJECT_PROP),
    ] {
        if categories & category != 0 {
            flags.object |= object;
        }
    }
    if flags.object & OBJECT_CHARACTER != 0 {
        flags.node |= NODE_CHARACTER;
    }
    if has_pssm {
        flags.node &= !NODE_NO_PSSM;
    }
    flags
}

#[cfg(test)]
mod tests;
