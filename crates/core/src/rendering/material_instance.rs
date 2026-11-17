//! A material object instance's rules (`Graphics::MaterialObjectInstance`): the material object an instance takes
//! (`SetMaterialObject` 0x004F49B0) and the values its pass is given (`ApplyPassParameters` 0x004F3340); and the shader
//! families the host's materials draw a pass's pixel shader with, and the draw groups' order (moved from the app's
//! render/material.rs, #392).

/// The material object an invalid one is replaced by: `MaterialObjectManager::GetDefaultMaterialName` (0x004F6F30), the
/// string `FUN_00ACF000` makes at start-up.
pub const DEFAULT_MATERIAL_OBJECT: &str = "Default_Miss01.mao";

/// `SetMaterialObject` (0x004F49B0): the name of the material object an instance takes. The one given when
/// `MaterialObject::IsValid` (0x004FE920, the flag `ApplyMaterialDefaults` 0x00502BB0 leaves) says so (0x004F49EC), else
/// the default material object (`MaterialObjectManager::GetObject` of the default name). The flag is clear when the
/// object's material is not valid (`Material::Validate` 0x00503240: it has a valid semantic, any of them, not the
/// object's own). `ApplyParamDefaults` 0x005028C0 can clear it too, but only for a Vector4f array parameter with no
/// "has a value" byte, which `MaterialArtVector4f::SetDefault` 0x0050F540 sets for every parameter a .mat makes
/// (0x0050F540's first statement, called by `CreateArt` with the empty text where there is no Default): never.
pub fn set_material_object(name: &str, material_valid: bool) -> &str {
    if material_valid { name } else { DEFAULT_MATERIAL_OBJECT }
}

/// Whether an instance that kept its material object draws anything: not when its own semantic (the object's
/// `DefaultSemantic`, else the material's default) has no technique, valid being the other semantics' business only
/// for the material (`MaterialObjectInstance::Render` 0x004F5840 draws what the semantic's technique gives, 0x004F58FD).
pub fn instance_draws(own_semantic_valid: bool) -> bool {
    own_semantic_valid
}

/// The opacity at which `MaterialObjectInstance::Render` draws none of a faded instance's passes: the FLDZ at
/// 0x004F58DD, compared for equality with the override's mml_fOpacityMultiplier (0x004F58DF to 0x004F58E6).
pub const SKIPPED_OPACITY: f32 = 0.0;

/// `MaterialObjectInstance::Render` (0x004F5840): whether an instance with a semantic draws its technique's passes, the
/// fade considered. `override_applied` is whether its `MaterialStateOverride` put its states on the passes this frame
/// (+0xD1, the override's +0x1D, which `MaterialStateOverride::Apply` 0x004F5720 sets while the fade is on, +0xD0).
/// `opacity` is the override's mml_fOpacityMultiplier (+0xDC, the parameter `SetOpacity` 0x004F43C0 writes the fade's
/// opacity to), `None` before any opacity was set. A faded instance at an opacity of exactly 0 draws nothing (0x004F58E8:
/// Render returns at once). An opacity of -0 counts as 0, and a NaN is drawn: the FCOMP is unordered, and the JP at
/// 0x004F58E6 takes the draw. Any other opacity draws its passes under the override's states (0x004F58EF, the flag the
/// passes are given). An instance with no fade on draws them too. Whether it has a semantic at all is
/// [`instance_draws`].
pub fn render(override_applied: bool, opacity: Option<f32>) -> bool {
    !(override_applied && opacity == Some(SKIPPED_OPACITY))
}

/// `ApplyPassParameters` (0x004F3340): the value each of a pass's `requests` is given, in the pass's order. Nothing
/// is applied to an instance whose material object is not enabled (`enabled`, 0x004F3347). Each request asks the
/// instance's own value first (`ProvideParameter` 0x004F3050: its texture, float, vector, vector array and matrix
/// providers, a request taken by its kind and name) and the material object's default only where the instance
/// gave none (0x004F33A1, `MaterialObject::ProvideParameter` 0x004FF7A0); a request neither has a value for is left
/// out. The pass's parameter block chosen by index (0x004F334F, 0x004F335F) is not a thing here: values are
/// returned, not written into a block.
pub fn apply_pass_parameters<R, V>(
    enabled: bool,
    requests: &[R],
    instance: impl Fn(&R) -> Option<V>,
    object: impl Fn(&R) -> Option<V>,
) -> Vec<(&R, V)> {
    if !enabled {
        return Vec::new();
    }
    requests
        .iter()
        .filter_map(|request| {
            instance(request)
                .or_else(|| object(request))
                .map(|value| (request, value))
        })
        .collect()
}

/// `Graphics::MaterialObject::HasFloatParameter` (0x004FF3F0): whether a material object's table of one kind of
/// parameter, given as the names in it, holds `name`. The name is made its id (`MaterialParameterNames::GetOrAddId`
/// 0x00506D40, whose `hash_map` find 0x00A28B50 hashes and compares the characters as written, so "mml_fA" and
/// "mml_fa" are two names) and the id is looked up in the object's float table (+0xD0, `MapTryFind` 0x004F2F00), its
/// found byte returned (0x004FF420). Its kin are the same lookup in the other tables: `HasTextureParameter` 0x004FF330
/// (+0x78), `HasVector4ArrayParameter` 0x004FF3B0 (+0x90), `HasVector4Parameter` 0x004FF370 (+0xB0) and
/// `HasMatrixParameter` 0x004FF430 (+0xF8).
///
/// Left: 0x004FF3FB, 0x00506D8C-0x00506DFB: the names' registry (`MaterialParameterNames::Get` 0x00506CD0), which
/// gives an unknown name a new id under its lock; a name is its own id here, so there is none to grow. 0x004F2F2A: the
/// table is a `std::map` by id, here its names. 0x004F2F4F: the found node `MapTryFind` also hands back at +0 and +4
/// of its record, of which 0x004FF420 takes the byte at +8 alone.
pub fn has_float_parameter<'a>(table: impl IntoIterator<Item = &'a str>, name: &str) -> bool {
    table.into_iter().any(|own| own == name)
}

/// The kinds of parameter a morph node's material object can hold, each a map of its own in the object and in an
/// instance (`Morph::NodeInfo::ApplyMaterialParams` 0x005696E0 walks the object's at +0x78, +0x90, +0xB0 and +0xD0 in
/// this order): a name is one parameter per kind, and a value of one kind neither sets nor removes another kind's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ParameterKind {
    Texture,
    Vector4Array,
    Vector4,
    Float,
}

/// Parameters by kind and name: a morph node's material object's, or the ones an instance has of its own (the ones
/// its pass asks before its material object's, [`apply_pass_parameters`]).
pub type Parameters<P> = std::collections::BTreeMap<(ParameterKind, String), P>;

pub mod node;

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
/// The list is split at commas and spaces, empty names between them skipped (`wcstok` with ", ", 0x00AF0C98), and a name
/// that is no category adds nothing ([`parse_material_category`]).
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
pub const OBJECT_CHARACTER: u32 = crate::rendering::scene_object::FLAG_0X100;
/// The object flag a prop-class mesh gives its object (the `PUSH 0x10000` at 0x0055A2D5): what makes its level meshes
/// lit as props (the light manager's `OWNER_PROP`).
pub const OBJECT_PROP: u32 = crate::rendering::lights::manager::OWNER_PROP;
/// The mesh node's own flag (its renderable's +0x24, the object's +0x1A4) a character-category mesh sets (the
/// `OR EAX, 0x4000` at 0x0055A296): lit as a moving object (the light manager's `LIT_AS_FIGURE`).
pub const NODE_CHARACTER: u32 = crate::rendering::lights::manager::LIT_AS_FIGURE;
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

/// `GraphicsStructures::Morph::NodeInfo::ApplyMaterialParams` (0x005696E0): a morph node's material parameters put
/// on a mesh node's material object instance, or taken off it. Nothing is done for a node with no material object
/// (`node`, 0x005696E9: `Morph::ReadNode` 0x00588A60 makes one only for a node that lists a texture, a vector or a
/// float) or where there is no instance (0x005696F6). Otherwise every parameter the node's object holds is, by its
/// kind and name, removed from the instance's own when `remove` is set (0x0056976D, 0x0056987E, 0x0056995D,
/// 0x00569A3C: the instance's pass then has the material object's value again) and else set there to a copy of the
/// node's value, in place of one the instance had (0x005697CB, 0x005698B6, 0x00569995, 0x00569A74; a texture by the
/// name of the node's, 0x005697C0). What the instance has under other names and kinds stays.
///
/// Not here: a texture parameter whose texture is null is removed rather than set (0x00569794), which no node has
/// (`ReadNode` skips an empty name at 0x0058905E, and `TextureManager::Load` 0x00845D80 answers a name it does not
/// find with the missing texture); and the object's matrix parameters (+0xF8, 0x00569ABF), which neither writer of a
/// node's object sets (`ReadNode`, `Morph::ApplyMaterialParameters` 0x00570B30).
pub fn apply_material_params<P: Clone>(
    node: Option<&Parameters<P>>,
    instance: Option<&mut Parameters<P>>,
    remove: bool,
) {
    let (Some(node), Some(instance)) = (node, instance) else {
        return;
    };
    for (parameter, value) in node {
        if remove {
            instance.remove(parameter);
        } else {
            instance.insert(parameter.clone(), value.clone());
        }
    }
}

/// The mode [`apply_morph`] puts a morph on in: its parameters set, its vertices taken (the `SUB EAX, 0x0` at 0x0055B585).
pub const MORPH_MODE_APPLY: i32 = 0;
/// The mode that sets the morph's parameters and takes no vertices (the `SUB EAX, 0x1` at 0x0055B58E).
pub const MORPH_MODE_PARAMETERS: i32 = 1;
/// The mode that takes the morph's parameters off and its vertices again: one past [`MORPH_MODE_PARAMETERS`], the
/// second `SUB EAX, 0x1` (0x0055B593) after the first's.
pub const MORPH_MODE_REMOVE: i32 = MORPH_MODE_PARAMETERS + 1;

/// `GraphicsStructures::ObjectNodeMesh::ApplyMorph` (0x0055B540), its own part after `ObjectNode::ApplyMorph`
/// (0x0055EC80, the node's translation and the morph node's offset, which it calls first and whose answer it returns):
/// the morph node of the mesh node's name (`morph_node`, the default node of `FindOrDefault` 0x00680000 where the morph
/// has none: no parameters, no vertices) is applied to the mesh node's material instance (`instance`, slot +0x18 of
/// the node's renderable at +0x180) by `mode`, and the answer is whether the mesh node then takes the morph's vertices
/// (`ObjectNodeMesh::ApplyMorphVertices` 0x0057D430, called on the node's mesh resource at +0x174).
///
/// Nothing is done for a mesh node with no chunk (`has_chunk`, the resource's +0x14C, 0x0055B560) or a mode other than
/// the three (0x0055B596). [`MORPH_MODE_APPLY`] and [`MORPH_MODE_PARAMETERS`] set the node's parameters
/// ([`apply_material_params`] with remove clear, 0x0055B622, 0x0055B5FC), [`MORPH_MODE_REMOVE`] takes them off (remove
/// set, 0x0055B5AB). [`MORPH_MODE_APPLY`] and [`MORPH_MODE_REMOVE`] then take the vertices where the morph node has
/// some (`morph_has_vertices`, its +0x10, 0x0055B62E and 0x0055B5B7) and the caller's byte argument (`skip_vertices`,
/// 0x0055B634 and 0x0055B5C1) is clear; [`MORPH_MODE_PARAMETERS`] never does.
pub fn apply_morph<P: Clone>(
    has_chunk: bool,
    morph_node: Option<&Parameters<P>>,
    morph_has_vertices: bool,
    instance: Option<&mut Parameters<P>>,
    skip_vertices: bool,
    mode: i32,
) -> bool {
    if !has_chunk {
        return false;
    }
    let takes_vertices = match mode {
        MORPH_MODE_APPLY => {
            apply_material_params(morph_node, instance, false);
            true
        }
        MORPH_MODE_PARAMETERS => {
            apply_material_params(morph_node, instance, false);
            false
        }
        MORPH_MODE_REMOVE => {
            apply_material_params(morph_node, instance, true);
            true
        }
        _ => false,
    };
    takes_vertices && morph_has_vertices && !skip_vertices
}

/// `MaterialObjectManager::Load` (0x004F72D0): the resource a material object is read from, `exists` saying whether the
/// install has a resource of that name. The name is made a ".mao" one when it is shorter than 4 characters or does not end
/// in ".mao" (0x004F735C, 0x004F738F, case-insensitive); "X.mao.xml" is looked up first, and "X.mao" only when it is
/// not found (0x004F7485). `None` when neither is (0x004F74FF: nothing is parsed, the object stays null and
/// `GetObject` 0x004F78E0 takes the default material object).
pub fn material_object_resource(name: &str, exists: impl Fn(&str) -> bool) -> Option<String> {
    let lower = name.to_ascii_lowercase();
    let mao = if lower.ends_with(".mao") {
        name.to_owned()
    } else {
        format!("{name}.mao")
    };
    let xml = format!("{mao}.xml");
    if exists(&xml) {
        Some(xml)
    } else if exists(&mao) {
        Some(mao)
    } else {
        None
    }
}

/// The material objects a `MaterialObjectManager` holds, by name, and the way it reads one it does not.
pub trait MaterialObjectManager {
    /// A held material object (the exe's reference-counted handle).
    type Object: Clone;
    /// `Find` 0x004F7230: the object held under `name`, if any.
    fn find(&self, name: &str) -> Option<Self::Object>;
    /// `Load` 0x004F72D0: the object read from `name`'s resource ([`material_object_resource`]); `None` when there is no
    /// resource or it does not parse.
    fn load(&mut self, name: &str) -> Option<Self::Object>;
    /// `Register` 0x004F7830: holds a loaded object under `name`.
    fn register(&mut self, name: &str, object: Self::Object);
}

/// `MaterialObjectManager::GetObject` (0x004F78E0): the material object of `name`. The one held under it (0x004F7930);
/// else the one loaded from its resource, which is registered (0x004F7967); else, when that gives no object, the default
/// material object ([`DEFAULT_MATERIAL_OBJECT`], 0x004F6F30), asked for the same way (0x004F7991). The name that gave
/// no object being the default's, compared case-insensitively (0x004F797C), it is not asked again and there is none.
pub fn get_object<M: MaterialObjectManager + ?Sized>(manager: &mut M, name: &str) -> Option<M::Object> {
    if let Some(held) = manager.find(name) {
        return Some(held);
    }
    if let Some(loaded) = manager.load(name) {
        manager.register(name, loaded.clone());
        return Some(loaded);
    }
    if name.eq_ignore_ascii_case(DEFAULT_MATERIAL_OBJECT) {
        None
    } else {
        get_object(manager, DEFAULT_MATERIAL_OBJECT)
    }
}

/// The resource whose texture request is given a substitute, compared with the resource lowercased (A to Z only,
/// `String::ToLowerAscii` 0x004C3970): the wide string at 0x00AF41B0.
const LIGHTMAP_RESOURCE: &str = "lm.dds";

/// The substitute of an `lm.dds` request where the game does not render: the wide string at 0x00AF4194.
pub const DEFAULT_BLACK: &str = "Default_Black";

/// The character a request's resource is cut at: the 0x2E pushed at 0x00500EFB.
const EXTENSION_DOT: char = '.';

/// One of a material object's texture declarations (`Graphics::MaterialTextureDeclaration`, 0x40 bytes, the vector
/// at the object's +0x10C that `GetDeclaredTextures` 0x004FE910 gives): a RequiresID texture, which
/// `ApplyDeclaredTextures` (0x004F6310) binds as `base` + a variant + `extension`, or as `substitute` where there is
/// no variant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextureRequest {
    /// The parameter the texture is for (+0x00, the name's id in `MaterialParameterNames`, 0x00506D40: a name has
    /// one id, so the name is the id here).
    pub name: String,
    /// The resource up to its first '.', as written (+0x04): the whole resource when it has none.
    pub base: String,
    /// The resource from its first '.' on, the dot with it (+0x20): empty when it has none.
    pub extension: String,
    /// The texture bound where there is no variant (+0x3C, a name's id). `None` is the value the record's
    /// constructor (0x004F26B0) leaves, which `AddTextureRequest` writes only for `lm.dds`.
    pub substitute: Option<String>,
}

/// `Graphics::MaterialObject::AddTextureRequest` (0x00500DF0): a RequiresID texture of a material object (the
/// builder's call at 0x005078AD, made in place of `SetTextureParameterByName`) is appended to the object's
/// `requests` (0x00500F8A) as its parameter `name` and its `resource` cut at the first '.' (0x00500EFF: "LM.dds" is
/// "LM" and ".dds"; with no '.' the whole is the base, 0x00500F0B).
///
/// A resource that is "lm.dds" once lowercased (0x00500E62, 0x00500E76), and no other, is given a substitute:
/// `missing_texture`, the texture manager's name for a texture it does not find (the global string 0x00C39DA0, which
/// `TextureManager::Load` 0x00845D80 loads in its place at 0x008461CA), when `rendering` (the graphics object
/// 0x00C31650 is there and its slot 0xF8 answers true, 0x00500E98 and 0x00500EA8: `TreeLodFactor::rendering_enabled`),
/// else [`DEFAULT_BLACK`] (0x00500EC1).
pub fn add_texture_request(
    requests: &mut Vec<TextureRequest>,
    name: &str,
    resource: &str,
    rendering: bool,
    missing_texture: &str,
) {
    let substitute = (resource.to_ascii_lowercase() == LIGHTMAP_RESOURCE)
        .then(|| if rendering { missing_texture } else { DEFAULT_BLACK }.to_owned());
    let (base, extension) = resource.split_at(resource.find(EXTENSION_DOT).unwrap_or(resource.len()));
    requests.push(TextureRequest {
        name: name.to_owned(),
        base: base.to_owned(),
        extension: extension.to_owned(),
        substitute,
    });
}

/// The declared parameter name `ApplyDeclaredTextures` binds under [`LIGHTMAP_PARAMETER`] instead: the wide string
/// "lightmap" at 0x00AF282C, compared with case (`std::operator==` 0x004C0E10 at 0x004F6431).
const LIGHTMAP_DECLARATION: &str = "lightmap";

/// The parameter a lightmap is bound to: the wide string "mml_tLightmap" at 0x00AF2810 (0x004F643A).
pub const LIGHTMAP_PARAMETER: &str = "mml_tLightmap";

/// `Graphics::MaterialObjectInstance::ApplyDeclaredTextures` (0x004F6310): the textures an instance binds for its material
/// object's declared textures (`requests`, `GetDeclaredTextures` 0x004FE910) given a texture variant `infix`, as
/// (parameter, texture) pairs in the declarations' order. With an infix, each is its `base` + the infix + its `extension`
/// (0x004F63CE to 0x004F63F1). With none, each is its `substitute` (0x004F63F8, the name of its +0x3C). A declaration whose
/// texture is empty, a substitute it has none of, binds nothing (0x004F6417). A declaration named "lightmap" is bound to
/// [`LIGHTMAP_PARAMETER`] (0x004F6438), any other to its own name (0x004F646C). Callers: a mesh node's instantiation with
/// the empty infix (`ObjectNodeMeshBlueprint::Instantiate` 0x0057D23E), and `ObjectNodeMesh::ApplyTextureVariant`
/// (0x0055AB10) with the object's variant + the node's name, or the empty one for an object with no variant.
///
/// Left: the graphics object's byte +0xC6 (0x004F637A), which when clear binds the substitute under any infix
/// (0x004F63C7): its constructor sets it (0x0052ADCC) and its one setter, `IGraphicsInternal::SetFlag_0xC6` 0x00527770,
/// has no direct caller. Left to the vector's accessor: its out-of-range default (0x004F63B8), which a loop up to the
/// vector's own size (0x004F636C) never takes. The binding itself (`SetTextureParameter` 0x004F5CE0, which loads the
/// texture into the instance's map) is the caller's: a later binding of a parameter replaces an earlier one.
pub fn apply_declared_textures<'a>(requests: &'a [TextureRequest], infix: &str) -> Vec<(&'a str, String)> {
    requests
        .iter()
        .filter_map(|request| {
            let texture = if infix.is_empty() {
                request.substitute.clone()?
            } else {
                format!("{}{infix}{}", request.base, request.extension)
            };
            if texture.is_empty() {
                return None;
            }
            let parameter = if request.name == LIGHTMAP_DECLARATION {
                LIGHTMAP_PARAMETER
            } else {
                request.name.as_str()
            };
            Some((parameter, texture))
        })
        .collect()
}

/// The game draws in the groups of `dadefaultsub.sub.xml` (packages/core/data/subqueuefiles.erf; core's SubmissionProgram,
/// DAOLib #293; dev/EFFECTS.md, "The draw order"), in the order the file lists them: among them the sky dome (`SkyDome`,
/// the clouds' draw among it), the water (`WaterPlanes`: "render water planes before everything else transparent"), and
/// `TransparentGeometry`, the emitters and the transparent class sorted farthest first. Paragon sorts its one transparent
/// phase by the eye's distance from each mesh's origin plus the material's bias (the sort key, `Transparent3d`'s
/// distance, which paragon's render/draw_order.rs puts in place of Bevy's view depth, #430), so a material is
/// given a bias of its group's distance in groups from `TransparentGeometry`, `GROUP_STEP` a group, past any depth a level
/// has: a water plane's middle can lie behind the camera (the Fade's, 1000 m square, put it after the anvil's fire and over
/// the flames, #212). `group` is the group the program puts the material in, the one that claims it
/// ([`daolib_sys::Materials::draw_group`]; a `keep copy` class draws it in an earlier group too) among `groups`
/// ([`daolib_sys::Materials::draw_groups`]); 0 where it is in none or the program has no `TransparentGeometry`.
pub fn order_bias(groups: &[String], group: Option<usize>) -> f32 {
    let Some(transparent) = groups.iter().position(|g| g == "TransparentGeometry") else {
        return 0.0;
    };
    group.map_or(0.0, |g| (g as f32 - transparent as f32) * GROUP_STEP)
}

/// The bias a group takes, per group from `TransparentGeometry` (see [`order_bias`]).
pub const GROUP_STEP: f32 = 1.0e5;

/// The pixel shader whose family draws a given one: an SM2_ shader whose listing does the same arithmetic as its
/// shader model 3 twin (the constants and the instruction kinds compared, 2026-11-03; SM2 spells a `lrp`, an `abs` or a
/// `mov` where SM3 has another form) is drawn by the twin's family. INFERRED (#169) for the water pair's specular
/// guard, where SM3 has one `cmp` more than SM2, and for the vertex shaders' sameness, which is not compared.
pub fn family_shader(pixel_shader: &str) -> &str {
    const TWINS: &[&str] = &[
        "black.psh",
        "vista3.psh",
        "sky.psh",
        "clouds.psh",
        "water0.psh",
        "water0nospec.psh",
        "waterflowing0.psh",
        "lava0.psh",
        "vfxchunky0.psh",
        "reticle.psh",
        "reticletint.psh",
        "vfx0_addv.psh",
        "vfx0_addv_alt.psh",
        "vfx0_alt.psh",
        "vfx0_atm.psh",
        "vfx0_dba.psh",
        "vfx0_volumetexture.psh",
        "vfx0_vt_addv.psh",
    ];
    match pixel_shader.strip_prefix("sm2_") {
        Some(rest) if TWINS.contains(&rest) => rest,
        _ => pixel_shader,
    }
}

/// [`DaoCharacterParams::variant`]'s x for HairAlpha.mat's hair cards (Hair0.psh).
pub const HAIR_VARIANT: u8 = 3;

/// [`DaoCharacterParams::variant`]'s x for Eye.mat's eyeball (Eye0.psh) and its lashes (Eyelash0.psh).
pub const EYE_VARIANT: u8 = 6;

pub const EYELASH_VARIANT: u8 = 7;

/// [`DaoCharacterParams::variant`]'s x for HairAlpha.mat's LOD2 and LOD3 semantics (Hair2.vsh with Hair2.psh,
/// Character.sta: opaque), a head's lower hair (model_lod.rs).
pub const HAIR2_VARIANT: u8 = 8;

/// [`DaoCharacterParams::variant`]'s x for Cloth.mat's Cloth1.psh with Cloth1.vsh (DAOElgaraShaders out-asm cloth1.vsh.fxo
/// and cloth1.psh.fxo, fxc /dumpbin, read 2026-10-24), on a level's banners, flags and tent cloth: Ch1 (variant 5)'s four
/// tints with the vertex's normal in place of the normal map (as Ch2), a heraldry map (smpHeraldry, s6) under the colour.
/// DAMshOpqe2S.sta and, for the Blend semantic, DAMshNorm2S.sta: both cull nothing.
pub const CLOTH_VARIANT: u8 = 9;

/// [`DaoCharacterParams::variant`]'s x for the `multnt` shaders (Ch1MulTnt.psh and its Ch2, Alph and Em twins; listing of
/// ch1multnt.psh from the install's shaders.erf, read against ch1notnt.psh and ch1.psh): Ch1ArmTnt's skin and tinted colours
/// multiplied on the texture, `decal x skin x (1 + (tinted - 1) x (w.r + w.g + w.b))`, and Ch1's four-channel tinted highlight.
pub const MULTNT_VARIANT: u8 = 10;

/// Which of the game's character shaders draws a pixel shader (in lower case): 0 Ch1ArmTnt, 1 Ch1NoTnt, 5 Ch1
/// (LerpedTint: helmets, weapons), 10 Ch1MulTnt. Each comes also as its Ch1Alph twin, which differs only in taking the
/// decal's alpha times the opacity as its alpha (Ch1AlphArmTnt.psh against Ch1ArmTnt.psh), and as its Em twin, which adds the
/// emissive mask as light (`character_emissive`); the four tints with `em`, `alph`, and both (`ch1alphemmultnt.psh`) are
/// the install's. Each Ch2 shader is its Ch1 one's (`character_ch2`).
pub fn character_variant(pixel_shader: &str) -> Option<u8> {
    match pixel_shader {
        // Weapon1 (Weapon.mat) is Ch1 with a heraldry texture under the albedo (lerped to it by its alpha, the
        // highlight by the same) and an emissive mask added to the lit colour (weapon1.psh.asm lines 188-196):
        // the emissive mask by `character_emissive`, the heraldry in the noise slot (`dao_character.wesl`).
        "weapon1.psh" => return Some(5),
        "cloth1.psh" => return Some(CLOTH_VARIANT),
        _ => {}
    }
    let name = pixel_shader.strip_suffix(".psh")?;
    let rest = name.strip_prefix("ch1").or_else(|| name.strip_prefix("ch2"))?;
    let rest = rest.strip_prefix("alph").unwrap_or(rest);
    let rest = rest.strip_prefix("em").unwrap_or(rest);
    match rest {
        "armtnt" => Some(0),
        "notnt" => Some(1),
        "" => Some(5),
        "multnt" => Some(MULTNT_VARIANT),
        _ => None,
    }
}

/// Whether a character pixel shader reads the emissive mask (smpEmissiveMask, s4) and adds it to the lit colour as light:
/// the `em` variants of Ch1, Ch2 and Weapon1 (DAOElgaraShaders' survey of Character.mat: `D * albedo + emissive`, then the
/// highlights).
pub fn character_emissive(pixel_shader: &str) -> bool {
    ["ch1em", "ch2em", "ch1alphem", "ch2alphem"]
        .iter()
        .any(|prefix| pixel_shader.starts_with(prefix))
        || pixel_shader == "weapon1.psh"
}

/// Whether a character pixel shader writes the decal's alpha times the opacity (a Ch1Alph or Ch2Alph one), where the
/// others write the opacity alone; whether it is blended is its state's.
pub fn writes_decal_alpha(pixel_shader: &str) -> bool {
    pixel_shader.starts_with("ch1alph") || pixel_shader.starts_with("ch2alph")
}

/// Whether a character pixel shader is of the Ch2 family, which Char2.vsh feeds (Character.mat's L2 and L3 semantics, a
/// part's lower models: model_lod.rs). Each is its Ch1 twin with the normal map's lines taken out and the vertex's
/// normal, normalised, in their place (DAOElgaraShaders build/scratch/materials/listings: ch2armtnt.psh.asm against
/// ch1armtnt.psh.asm, and every other pair of the sixteen, differ in nothing else once the registers are set aside;
/// read 2026-10-23).
pub fn character_ch2(pixel_shader: &str) -> bool {
    pixel_shader.starts_with("ch2")
}

/// Reads a material object's "x y z w" vector parameter.
pub fn vector(value: &str) -> Option<[f32; 4]> {
    let v: Vec<f32> = value.split_whitespace().filter_map(|s| s.parse().ok()).collect();
    (v.len() == 4).then(|| [v[0], v[1], v[2], v[3]])
}

/// The opacity below which `AnimBase::ApplyModelOpacity` raises it (the FLDZ at 0x00A612D3, stored over it at 0x00A612E0).
pub const MODEL_OPACITY_FLOOR: f32 = 0.0;

/// The opacity from which `AnimBase::ApplyModelOpacity` ends the fade instead (the FLD1 at 0x00A61344).
pub const MODEL_OPACITY_FULL: f32 = 1.0;

/// What a model's opacity does to each of its meshes' materials (a model's, [`apply_model_opacity`], or a chunk tile's,
/// [`set_model_opacity`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ModelOpacity {
    /// A model's below 1, a tile's away from 1: mml_fOpacityMultiplier is the opacity itself (`SetMaterialOpacity`
    /// 0x004F4900 -> `SetOpacity` 0x004F43C0 writes it over the instance's own), the pass blended under mode 4
    /// ([`FadeMode::Model`]) or mode 5 ([`FadeMode::Tile`]).
    Faded(f32),
    /// A model's at 1 or more, or NaN; a tile's within 0.001 of 1: `MaterialStateOverride::End` (0x004F3200): the pass's
    /// own state again, the multiplier [`ENDED_MULTIPLIER`].
    Ended,
}

/// `AnimBase::ApplyModelOpacity` (0x00A61280): a model given an opacity. Below 0 it is 0 (0x00A612D5-0x00A612E0; a NaN is
/// kept, the FCOM being unordered); below 1 every mesh is faded to it, else every mesh's fade ends (the FCOMP at 0x00A61346,
/// whose JNZ at 0x00A6134F takes the end for 1, more, or a NaN). A mesh is faded only from idle or from mode 4 already
/// (`IsIdle` 0x004F25B0, `SetMaterialOpacity`'s mode test 0x004F4907): Paragon's model fades and its roof cutoff never
/// share a mesh. Not drawn here: the nodes' flag 0x10 (Umbra's occluder property, 0x0053AD40) and the caller's 0x80000,
/// the object's flag 0x4000 (slots 0x9C and 0xA0, its Umbra proxy) and the last opacity kept at 0x00C4C150, none of which
/// Paragon has a reader of.
pub fn apply_model_opacity(opacity: f32) -> ModelOpacity {
    let opacity = if opacity < MODEL_OPACITY_FLOOR {
        MODEL_OPACITY_FLOOR
    } else {
        opacity
    };
    if opacity < MODEL_OPACITY_FULL {
        ModelOpacity::Faded(opacity)
    } else {
        ModelOpacity::Ended
    }
}

/// The opacity `ChunkTile::SetModelOpacity` ends a tile model's fade at, within [`TILE_OPACITY_TOLERANCE`] (the double
/// 1.0 at 0x00ADE218, subtracted at 0x005CC804).
pub const TILE_OPACITY_FULL: f64 = 1.0;

/// How near [`TILE_OPACITY_FULL`] `ChunkTile::SetModelOpacity` takes an opacity as full (the float 0.001 at 0x00AE7110,
/// compared at 0x005CC81E).
pub const TILE_OPACITY_TOLERANCE: f32 = 0.001;

/// `EC::ChunkTile::SetModelOpacity` (0x005CC7D0): a chunk tile's detail model given an opacity, as its two cross-faded
/// details are (`ChunkTile::Update` 0x005CD180, `ChunkTile::PlaceModel` 0x005CC9E0). The opacity less 1, as a float, is
/// taken within [`TILE_OPACITY_TOLERANCE`] of none (the FCOMP at 0x005CC81E, whose JNP at 0x005CC829 takes the end only
/// for a strict less; a NaN is unordered and fades): there every mesh's mode-5 fade ends (`MaterialStateOverride::End`
/// 0x004F3200, called only on an override in mode 5, 0x005CC9A8: a mesh never faded, or faded by another mode, is left as
/// it is); else every mesh is faded to the opacity itself under mode 5 ([`ModelOpacity::Faded`], the opacity unclamped),
/// entered from idle (`IsIdle` 0x004F25B0, then `Reset` and the states 0x005CC8BC-0x005CC906) or rewritten in mode 5
/// already (`SetMaterialOpacity` 0x004F4900), a mesh in another mode left as it is (0x005CC8BA). The callers give it 0 to
/// 1 only: 0 and 1 (0x005CCA90, 0x005CCB94), 1 (0x005CD1C9), and the sine fade's twice its progress or twice what is left
/// of it (0x005CD207, 0x005CD219), so `SetMaterialOpacity`'s skip of a negative's write (0x004F4911) is never taken.
/// Not drawn here: the nodes' flag 0x20, set while faded and cleared at the end (0x005CC917-0x005CC929,
/// 0x005CC9B4-0x005CC9C6) for Umbra (`SyncUmbraProperties` 0x0053AD40), which Paragon has no reader of.
pub fn set_model_opacity(opacity: f32) -> ModelOpacity {
    if ((f64::from(opacity) - TILE_OPACITY_FULL) as f32).abs() < TILE_OPACITY_TOLERANCE {
        ModelOpacity::Ended
    } else {
        ModelOpacity::Faded(opacity)
    }
}

/// The cutoff from which `EclipseUmbraScene::ApplyCutoffToMesh` leaves a mesh as it is (the FLD1 at 0x0046696B).
pub const CUTOFF_FULL: f32 = 1.0;

/// The cutoff at or below which `EclipseUmbraScene::ApplyCutoffToMesh` hides the mesh (the FLDZ at 0x0046697B).
pub const CUTOFF_HIDDEN: f32 = 0.0;

/// What the roofs' cutoff does to a cut-away mesh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CutoffToMesh {
    /// At 1 or more: nothing is done to its material, which keeps the last fade it was given (no `End` is called, and
    /// the override stays on: `MaterialObjectInstance::Render` 0x004F58B4 applies it while its +0x1C is set, which only
    /// `Reset` 0x004F44C0 and `End` 0x004F3200 clear, neither called on a cut-away mesh). The mesh is shown.
    Kept,
    /// At 0 or less: the mesh is hidden (the caller, 0x00467169, sets the node's flag 0x100 on the true returned) and its
    /// material left as it is.
    Hidden,
    /// Between: mml_fOpacityMultiplier is the cutoff itself (`SetMaterialOpacity` 0x004F4900 -> `SetOpacity` 0x004F43C0
    /// writes it over the instance's own), the pass blended under mode 0 (entered from idle, 0x004669C5-0x004669F6).
    /// The mesh is shown.
    Faded(f32),
}

/// `EclipseUmbraScene::ApplyCutoffToMesh` (0x00466930): a cut-away mesh given the scene's cutoff. The FCOMP at 0x0046696D
/// passes only a cutoff below 1 (JNP at 0x00466975: 1 or more returns at once); below it, the FCOMP at 0x0046697D hides one
/// at 0 or less (0x00466985) and fades the rest. The roofs' fade (`paragon_core::game_modes::roof_fade::RoofFade`) runs between 0 and 1,
/// never a NaN (which the exe takes to the fade, where `SetMaterialOpacity`'s FCOM at 0x004F4911 skips the write).
/// Not drawn here: the node's flag bit 0 (cleared at 0x0046695E, set again at 0x00466991 and 0x00466A09 for a mesh hidden
/// or faded), which only Umbra reads (`SetCutoff` 0x004670C0 makes a node with it or 0x10 no occluder; `SyncUmbraProperties`
/// 0x0053AD40 looks at 0x400, 0x100, 0x200 and 0x10), and the mesh whose override is in another mode (0x004669C3, left as
/// it is): a cut-away mesh is a room's level mesh, which the model's, the tile's and the trees' fades never reach.
pub fn apply_cutoff_to_mesh(cutoff: f32) -> CutoffToMesh {
    if cutoff >= CUTOFF_FULL {
        CutoffToMesh::Kept
    } else if cutoff <= CUTOFF_HIDDEN {
        CutoffToMesh::Hidden
    } else {
        CutoffToMesh::Faded(cutoff)
    }
}

/// Which of the game's static shaders a [`DaoStatic`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StaticVariant {
    /// Static1.psh: opaque.
    Opaque = 0,
    /// Static1_Alpha.psh: blended by the diffuse texture's alpha.
    Alpha = 1,
    /// Static1_Punch.psh: cut out where the diffuse texture's alpha is under 0.3.
    Punch = 2,
    /// Black.psh.
    Black = 3,
    /// Prop1.psh: no lightmap; the room probe's irradiance and an emissive mask.
    Prop = 4,
    /// PropAlpha1.psh: Prop1 blended by the diffuse texture's alpha.
    PropAlpha = 5,
    /// Prop1_Punch.psh: Prop1 cut out where the diffuse texture's alpha times the opacity is under 0.3.
    PropPunch = 6,
    /// Static1_Relief.psh: Static1 with the uv walked through a height map (smpReliefMap) first.
    Relief = 7,
    /// Static3.psh: the far level meshes' vertex-lit shader (static.mat's LOD3): lightmap, the
    /// lamps and sun worked out at the vertices, no normal map or highlight.
    Static3 = 8,
    /// Static3_Alpha.psh: Static3 with the diffuse texture's alpha times the opacity as its alpha (static.mat's LOD3Punch).
    Static3Alpha = 9,
}

/// Which of the game's lighting models a static shader is, `DaoStaticParams::variant`'s z: the shader model and detail
/// level it belongs to (Static.mat's Default semantic picks Static1.psh at detail 2 and 3, Static1_Fast.psh at 1 and
/// SM2_Static3.psh at 0, through `SelectTechnique` 0x005073C0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StaticModel {
    /// The shader model 3 listings at detail 2 and 3.
    Full = 0,
    /// Static1_Fast.psh (detail 1): Static1.psh with the points' and the dynamic light's highlights left out and the
    /// shadow's maps read once.
    Fast = 1,
    /// The SM2_ shaders (detail 0): half-lambert diffuse from the first lamp and the sun, no normal map, no shadow.
    Sm2 = 2,
}

/// A static pixel shader of the game's: its [`StaticVariant`] and [`StaticModel`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StaticShader {
    pub variant: StaticVariant,
    pub model: StaticModel,
}

impl StaticShader {
    /// The shader a pixel shader of the game's is, by its name in lower case.
    pub fn of(pixel_shader: &str) -> Option<Self> {
        let (name, model) = match pixel_shader.strip_prefix("sm2_") {
            Some(rest) => (rest, StaticModel::Sm2),
            None if pixel_shader == "static1_fast.psh" => ("static1.psh", StaticModel::Fast),
            None => (pixel_shader, StaticModel::Full),
        };
        let variant = match name {
            "static3_alpha.psh" => StaticVariant::Static3Alpha,
            // SM2_Static1_Relief.psh's listing is SM2_Static1.psh's to the instruction (the walk is SM3's alone).
            other => StaticVariant::of(other)?,
        };
        Some(Self { variant, model })
    }
}

impl StaticVariant {
    /// The variant drawing with a pixel shader of the game's, by its name in lower case.
    pub fn of(pixel_shader: &str) -> Option<Self> {
        match pixel_shader {
            "static1.psh" => Some(Self::Opaque),
            "static1_alpha.psh" => Some(Self::Alpha),
            "static1_punch.psh" => Some(Self::Punch),
            "black.psh" => Some(Self::Black),
            "prop1.psh" => Some(Self::Prop),
            "propalpha1.psh" => Some(Self::PropAlpha),
            "prop1_punch.psh" => Some(Self::PropPunch),
            "static1_relief.psh" => Some(Self::Relief),
            "static3.psh" => Some(Self::Static3),
            _ => None,
        }
    }
}

/// Which of the game's terrain pixel shaders a [`DaoTerrain`] is, `DaoTerrainParams::model`'s x.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerrainModel {
    /// Terrain1.psh with Terrain2.vsh (detail 2 and 3).
    Terrain1 = 0,
    /// Terrain3.psh with Terrain3.vsh (LowLod, and HighLod at detail 1).
    Terrain3 = 1,
    /// SM2_Terrain3.psh with SM2_Terrain3.vsh (every semantic at detail 0).
    Sm2Terrain3 = 2,
}

impl TerrainModel {
    /// The model drawing with a pixel shader of the game's, by its name in lower case.
    pub fn of(pixel_shader: &str) -> Option<Self> {
        match pixel_shader {
            "terrain1.psh" => Some(Self::Terrain1),
            "terrain3.psh" => Some(Self::Terrain3),
            "sm2_terrain3.psh" => Some(Self::Sm2Terrain3),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x004F6660: each category name gives its own bit, transparent the lowest and LowLOD 1 << 37, the last six in the
    /// high word (EDX).
    #[test]
    fn each_material_category_gives_its_bit() {
        let expected: [&str; 38] = [
            "transparent",
            "additive",
            "opaque",
            "punchthrough",
            "debug",
            "primitive",
            "emitter",
            "vista",
            "Occluder",
            "terrain",
            "character",
            "shadowreceiver",
            "cloth",
            "speedtree",
            "static1",
            "static2",
            "static3",
            "static0",
            "eye",
            "hair",
            "weapon",
            "sky",
            "tooloverlay",
            "3dgui",
            "face",
            "closeup",
            "2dgui",
            "distortion",
            "prop",
            "emittergroup",
            "MultipassHair",
            "Black",
            "distortion_diffuse",
            "emittersplat",
            "water",
            "transparent_body",
            "StaticBlendFlat",
            "LowLOD",
        ];
        for (i, name) in expected.iter().enumerate() {
            assert_eq!(parse_material_category(name), 1u64 << i, "{name}");
        }
        assert_eq!(parse_material_category("Black"), 0x8000_0000);
        assert_eq!(parse_material_category("distortion_diffuse"), 0x1_0000_0000);
        assert_eq!(parse_material_category("LowLOD"), 0x20_0000_0000);
    }

    /// `_wcsicmp`: a category's name is matched whatever its case.
    #[test]
    fn material_category_ignores_case() {
        assert_eq!(parse_material_category("OPAQUE"), 4);
        assert_eq!(parse_material_category("Opaque"), 4);
        assert_eq!(parse_material_category("occluder"), 0x100);
        assert_eq!(parse_material_category("lowlod"), 1 << 37);
        assert_eq!(parse_material_categories("ShadowReceiver"), 0x800);
        assert_eq!(parse_material_categories("TERRAIN, multipasshair"), 0x200 | 0x4000_0000);
        // Only A to Z fold: the Kelvin sign is not a k.
        assert_eq!(parse_material_category("s\u{212A}y"), 0);
    }

    /// 0x004F6A51: a name that is no category gives 0; a name is matched whole, a separator in it included.
    #[test]
    fn unknown_category_gives_nothing() {
        assert_eq!(parse_material_category("glass"), 0);
        assert_eq!(parse_material_category(""), 0);
        assert_eq!(parse_material_category("opaque "), 0);
    }

    /// 0x004F6BA4 to 0x004F6BA6: every name's bits are or'd, the high word's (EDX) with the low's (EAX); the whole
    /// table in one list gives all 38 bits.
    #[test]
    fn categories_or_together_low_and_high_words() {
        assert_eq!(parse_material_categories("opaque,terrain"), 4 | 0x200);
        assert_eq!(
            parse_material_categories("Black, LowLOD, transparent"),
            0x8000_0000 | (1 << 37) | 1
        );
        assert_eq!(
            parse_material_categories("water,StaticBlendFlat"),
            (1 << 34) | (1 << 36)
        );
        let all = MATERIAL_CATEGORIES.map(|(name, _)| name).join(", ");
        assert_eq!(parse_material_categories(&all), (1 << 38) - 1);
    }

    /// `wcstok` with ", ": a comma, a space, or any mix of the two ends a name; nothing else does.
    #[test]
    fn categories_split_at_commas_and_spaces() {
        assert_eq!(parse_material_categories("opaque,terrain"), 4 | 0x200);
        assert_eq!(parse_material_categories("opaque terrain"), 4 | 0x200);
        assert_eq!(
            parse_material_categories("opaque, terrain sky,eye"),
            4 | 0x200 | 0x20_0000 | 0x4_0000
        );
        assert_eq!(parse_material_categories("opaque;terrain"), 0);
        assert_eq!(parse_material_categories("opaque\tterrain"), 0);
    }

    /// 0x0055A1C3..0x0055A1EA: a terrain semantic flags its object 0x400 and leaves the node as it was.
    #[test]
    fn a_terrain_mesh_flags_its_object_terrain() {
        let flags = create_material_instance(parse_material_category("terrain"), false, 0x21);
        assert_eq!(
            flags,
            MeshInstanceFlags {
                object: OBJECT_TERRAIN,
                node: 0x21
            }
        );
        assert_eq!(OBJECT_TERRAIN, 0x400);
    }

    /// 0x0055A1F7..0x0055A21E: water's bit is in the high dword (EDX, 1 << 34), and gives the object 0x40000.
    #[test]
    fn a_water_mesh_flags_its_object_water_from_the_high_word() {
        let flags = create_material_instance(1 << 34, false, 0);
        assert_eq!(
            flags,
            MeshInstanceFlags {
                object: OBJECT_WATER,
                node: 0
            }
        );
        assert_eq!(OBJECT_WATER, 0x4_0000);
    }

    /// 0x0055A22B..0x0055A252: a vista semantic flags its object 0x800.
    #[test]
    fn a_vista_mesh_flags_its_object_vista() {
        let flags = create_material_instance(parse_material_categories("Opaque, Vista"), false, 0);
        assert_eq!(
            flags,
            MeshInstanceFlags {
                object: OBJECT_VISTA,
                node: 0
            }
        );
        assert_eq!(OBJECT_VISTA, 0x800);
    }

    /// 0x0055A25F..0x0055A29D: a character semantic flags its object 0x100 and ORs 0x4000 into the node, its other bits
    /// kept; the node bit is what the light manager lights as a figure.
    #[test]
    fn a_character_mesh_flags_its_object_and_its_node() {
        let flags = create_material_instance(parse_material_category("character"), false, 0x201);
        assert_eq!(
            flags,
            MeshInstanceFlags {
                object: OBJECT_CHARACTER,
                node: 0x201 | NODE_CHARACTER
            }
        );
        assert_eq!((OBJECT_CHARACTER, NODE_CHARACTER), (0x100, 0x4000));
        assert_eq!(
            crate::rendering::lights::manager::choice_for(
                crate::rendering::lights::manager::RENDERABLE_MESH,
                flags.node,
                flags.object
            ),
            Some(crate::rendering::lights::manager::LightsChoice::Figure)
        );
    }

    /// 0x0055A2B3..0x0055A2DA: a prop semantic (1 << 28) flags its object 0x10000, which the light manager reads as a prop.
    #[test]
    fn a_prop_mesh_flags_its_object_prop() {
        let flags = create_material_instance(1 << 28, false, 0);
        assert_eq!(
            flags,
            MeshInstanceFlags {
                object: OBJECT_PROP,
                node: 0
            }
        );
        assert_eq!(OBJECT_PROP, 0x1_0000);
        assert_eq!(
            crate::rendering::lights::manager::choice_for(
                crate::rendering::lights::manager::RENDERABLE_MESH,
                flags.node,
                flags.object
            ),
            Some(crate::rendering::lights::manager::LightsChoice::Level { prop: true })
        );
    }

    /// Each of the five tests is its own: several categories set every flag that applies; other categories, and an
    /// instance with no semantic (0, 0x004F2510), set none.
    #[test]
    fn categories_set_their_flags_each_and_others_none() {
        let all = parse_material_categories("terrain water vista character prop");
        assert_eq!(
            create_material_instance(all, false, 0),
            MeshInstanceFlags {
                object: OBJECT_TERRAIN | OBJECT_WATER | OBJECT_VISTA | OBJECT_CHARACTER | OBJECT_PROP,
                node: NODE_CHARACTER
            }
        );
        let others = parse_material_categories("opaque, static1, distortion_diffuse, transparent, sky");
        assert_eq!(
            create_material_instance(others, false, 0x7),
            MeshInstanceFlags { object: 0, node: 0x7 }
        );
        assert_eq!(create_material_instance(0, false, 0), MeshInstanceFlags::default());
    }

    /// 0x0055A320..0x0055A330: a material with a PSSM semantic clears the node's 0x20000 after the categories, the
    /// other bits kept; without one the node keeps it.
    #[test]
    fn a_pssm_semantic_clears_the_node_bit() {
        assert_eq!(NODE_NO_PSSM, 0x2_0000);
        let node = NODE_NO_PSSM | 0x5;
        assert_eq!(
            create_material_instance(0, true, node),
            MeshInstanceFlags { object: 0, node: 0x5 }
        );
        assert_eq!(
            create_material_instance(0, false, node),
            MeshInstanceFlags { object: 0, node }
        );
        let character = parse_material_category("character");
        assert_eq!(
            create_material_instance(character, true, node),
            MeshInstanceFlags {
                object: OBJECT_CHARACTER,
                node: 0x5 | NODE_CHARACTER
            }
        );
    }

    /// 0x0055A2DC..0x0055A30C, 0x00503140: the "PSSM" semantic is found among all the material's semantics by its name
    /// with the case ignored; another name, or no semantic, finds none.
    #[test]
    fn the_pssm_semantic_is_found_by_name_in_any_case() {
        assert_eq!(PSSM_SEMANTIC, "PSSM");
        assert!(has_pssm_semantic(["Default", "PSSM"]));
        assert!(has_pssm_semantic(["pssm", "Default"]));
        assert!(has_pssm_semantic(["Wireframe", "Pssm", "Blend"]));
        assert!(!has_pssm_semantic(["Default", "PSSMSkin", "PSS"]));
        assert!(!has_pssm_semantic([]));
        let node = create_material_instance(0, has_pssm_semantic(["Default", "pSSm"]), NODE_NO_PSSM | 0x1).node;
        assert_eq!(node, 0x1);
    }

    /// The level loader's prop test: a pass's RenderClass parsed is the semantic's categories, and only one naming prop
    /// flags the model's object; prop.mat's class does, DistortionMaskDiffuse.mat's Distortion_Diffuse does not.
    #[test]
    fn only_a_render_class_naming_prop_flags_the_object_prop() {
        let flags = |class: &str| create_material_instance(parse_material_categories(class), false, 0).object;
        assert_ne!(flags("Opaque, Prop") & OBJECT_PROP, 0);
        assert_ne!(flags("PunchThrough,prop") & OBJECT_PROP, 0);
        assert_eq!(flags("Distortion_Diffuse") & OBJECT_PROP, 0);
        assert_eq!(flags("Opaque,Static1") & OBJECT_PROP, 0);
    }

    /// `wcstok` skips runs of separators and the ones at a list's ends: they give no name, and an empty list or one of
    /// separators only gives 0 (0x004F6B95).
    #[test]
    fn empty_names_and_empty_lists_give_nothing() {
        assert_eq!(parse_material_categories(""), 0);
        assert_eq!(parse_material_categories(" , ,, "), 0);
        assert_eq!(parse_material_categories(" ,opaque ,  ,water, "), 4 | (1 << 34));
        assert_eq!(parse_material_categories(",,opaque"), 4);
        assert_eq!(parse_material_categories("opaque  "), 4);
    }

    /// A name that is no category adds nothing; the names around it still count.
    #[test]
    fn unknown_name_in_list_adds_nothing() {
        assert_eq!(parse_material_categories("opaque, glass, hair"), 4 | 0x80000);
        assert_eq!(parse_material_categories("opaque-hair"), 0);
    }

    /// A category named twice gives its bit once.
    #[test]
    fn repeated_category_counts_once() {
        assert_eq!(parse_material_categories("opaque, OPAQUE, opaque"), 4);
    }

    /// The texture manager's missing name, as a test gives it.
    const MISSING: &str = "default_missing";

    /// 0x0046696D-0x00466975: 1 or more returns at once, the mesh shown and its material untouched.
    #[test]
    fn a_cutoff_of_one_or_more_keeps_the_mesh_as_it_is() {
        assert_eq!(apply_cutoff_to_mesh(CUTOFF_FULL), CutoffToMesh::Kept);
        assert_eq!(apply_cutoff_to_mesh(2.0), CutoffToMesh::Kept);
    }

    /// 0x0046697D-0x004669A3: 0 or less hides the mesh and writes no opacity.
    #[test]
    fn a_cutoff_of_zero_or_less_hides_the_mesh() {
        assert_eq!(apply_cutoff_to_mesh(CUTOFF_HIDDEN), CutoffToMesh::Hidden);
        assert_eq!(apply_cutoff_to_mesh(-0.5), CutoffToMesh::Hidden);
    }

    /// 0x004669A6: between 0 and 1 the mesh is faded to the cutoff itself.
    #[test]
    fn a_cutoff_between_zero_and_one_fades_to_itself() {
        assert_eq!(apply_cutoff_to_mesh(0.5), CutoffToMesh::Faded(0.5));
        assert_eq!(apply_cutoff_to_mesh(0.999), CutoffToMesh::Faded(0.999));
        assert_eq!(apply_cutoff_to_mesh(0.001), CutoffToMesh::Faded(0.001));
    }

    /// 0x005CC804-0x005CC829: within 0.001 of 1, either side, a tile's fade ends; from 1.001 too.
    #[test]
    fn a_tile_opacity_within_a_thousandth_of_one_ends_the_fade() {
        assert_eq!(set_model_opacity(1.0), ModelOpacity::Ended);
        assert_eq!(set_model_opacity(1.0005), ModelOpacity::Ended);
        assert_eq!(set_model_opacity(0.9995), ModelOpacity::Ended);
    }

    /// The JNP at 0x005CC829 ends only on a strict less than 0.001: 0.998 and 1.002 fade, to themselves, unclamped,
    /// and so do 0 and a value past 1 (0x005CC894 hands the opacity as given to `SetMaterialOpacity`).
    #[test]
    fn a_tile_opacity_away_from_one_fades_to_itself() {
        assert_eq!(set_model_opacity(0.0), ModelOpacity::Faded(0.0));
        assert_eq!(set_model_opacity(0.5), ModelOpacity::Faded(0.5));
        assert_eq!(set_model_opacity(0.998), ModelOpacity::Faded(0.998));
        assert_eq!(set_model_opacity(1.002), ModelOpacity::Faded(1.002));
        assert_eq!(set_model_opacity(2.0), ModelOpacity::Faded(2.0));
    }

    /// The FCOMP at 0x005CC81E is unordered on a NaN: the JNP does not take the end, so it fades.
    #[test]
    fn a_nan_tile_opacity_fades_rather_than_ends() {
        assert!(matches!(set_model_opacity(f32::NAN), ModelOpacity::Faded(x) if x.is_nan()));
    }

    /// A tile's end is not a model's: 2 ends a model's fade (0x00A61346) but fades a tile's, and 0.9995 fades a model
    /// but ends a tile.
    #[test]
    fn a_tile_ends_near_one_where_a_model_ends_from_one_up() {
        assert_eq!(apply_model_opacity(2.0), ModelOpacity::Ended);
        assert_eq!(set_model_opacity(2.0), ModelOpacity::Faded(2.0));
        assert_eq!(apply_model_opacity(0.9995), ModelOpacity::Faded(0.9995));
        assert_eq!(set_model_opacity(0.9995), ModelOpacity::Ended);
    }

    fn request(name: &str, resource: &str, rendering: bool) -> TextureRequest {
        let mut requests = Vec::new();
        add_texture_request(&mut requests, name, resource, rendering, MISSING);
        assert_eq!(requests.len(), 1);
        requests.remove(0)
    }

    /// 0x00500F8A: one record a call, pushed at the back.
    #[test]
    fn each_call_appends_one_request_after_those_there() {
        let mut requests = Vec::new();
        add_texture_request(&mut requests, "first", "a.dds", true, MISSING);
        add_texture_request(&mut requests, "second", "b.dds", true, MISSING);
        add_texture_request(&mut requests, "first", "c.dds", true, MISSING);
        let bases: Vec<&str> = requests.iter().map(|r| r.base.as_str()).collect();
        assert_eq!(bases, ["a", "b", "c"]);
    }

    /// 0x00500E52: the record's slot is the name given.
    #[test]
    fn the_request_keeps_its_parameter_name_as_given() {
        assert_eq!(request("mml_tLightmap", "LM.dds", true).name, "mml_tLightmap");
        assert_eq!(request("lightmap", "x.dds", true).name, "lightmap");
    }

    /// 0x00500EFF, 0x00500F21, 0x00500F53: cut at the first '.', the dot going with the extension, case kept.
    #[test]
    fn a_resource_is_cut_at_its_first_dot() {
        let lm = request("n", "LM.dds", true);
        assert_eq!((lm.base.as_str(), lm.extension.as_str()), ("LM", ".dds"));
        let two = request("n", "a.b.dds", true);
        assert_eq!((two.base.as_str(), two.extension.as_str()), ("a", ".b.dds"));
        let leading = request("n", ".dds", true);
        assert_eq!((leading.base.as_str(), leading.extension.as_str()), ("", ".dds"));
    }

    /// 0x00500F09: no '.' and the whole resource is the base.
    #[test]
    fn a_resource_with_no_dot_is_all_base() {
        let whole = request("n", "Texture", true);
        assert_eq!((whole.base.as_str(), whole.extension.as_str()), ("Texture", ""));
    }

    /// 0x00500E62 to 0x00500EBA: lm.dds in any case, while the game renders, is substituted by the missing texture.
    #[test]
    fn lm_dds_in_any_case_takes_the_missing_texture_while_rendering() {
        for resource in ["lm.dds", "LM.dds", "Lm.DDS"] {
            assert_eq!(
                request("n", resource, true).substitute.as_deref(),
                Some(MISSING),
                "{resource}"
            );
        }
    }

    /// 0x00500EC1: not rendering, the substitute is Default_Black.
    #[test]
    fn lm_dds_takes_default_black_when_the_game_does_not_render() {
        for resource in ["lm.dds", "LM.dds"] {
            assert_eq!(
                request("n", resource, false).substitute.as_deref(),
                Some(DEFAULT_BLACK),
                "{resource}"
            );
        }
        assert_eq!(DEFAULT_BLACK, "Default_Black");
    }

    /// 0x00500E90: the whole lowercased name must be lm.dds, else +0x3C is not written.
    #[test]
    fn any_other_resource_gets_no_substitute() {
        for resource in ["lm2.dds", "lm", "xlm.dds", "lm.dds.dds", "lm.tga", "", "diffuse.dds"] {
            for rendering in [true, false] {
                assert_eq!(request("n", resource, rendering).substitute, None, "{resource}");
            }
        }
    }

    /// The substitute does not change the cut: an lm.dds request still has its base and extension as written, which
    /// `ApplyDeclaredTextures` (0x004F63CE) joins about the variant.
    #[test]
    fn a_substituted_request_is_still_cut_as_written() {
        let lm = request("n", "Lm.DDS", false);
        assert_eq!((lm.base.as_str(), lm.extension.as_str()), ("Lm", ".DDS"));
    }

    /// MaterialObjectInstance::SetMaterialObject 0x004F49B0: a material object whose IsValid flag is set is taken as
    /// given (0x004F49EC jumps to 0x004F4A2D).
    #[test]
    fn set_material_object_0x004f49b0_takes_a_valid_object_as_given() {
        assert_eq!(set_material_object("a.mao", true), "a.mao");
    }

    /// MaterialObjectInstance::SetMaterialObject 0x004F49B0: a material object whose IsValid flag is clear is replaced
    /// by the default material object, GetObject 0x004F78E0 of 0x004F6F30's name (0x004F49EE to 0x004F4A15).
    #[test]
    fn set_material_object_0x004f49b0_replaces_an_invalid_object_by_the_default() {
        assert_eq!(set_material_object("a.mao", false), DEFAULT_MATERIAL_OBJECT);
    }

    /// MaterialObjectInstance::SetMaterialObject 0x004F49B0: the replacement is made once. The default object is bound
    /// whether or not it is valid itself (0x004F4A2B jumps to 0x004F4A38 with no second IsValid test).
    #[test]
    fn set_material_object_0x004f49b0_binds_the_default_even_when_it_is_invalid() {
        assert_eq!(
            set_material_object(DEFAULT_MATERIAL_OBJECT, false),
            DEFAULT_MATERIAL_OBJECT
        );
        assert_eq!(
            set_material_object(set_material_object("a.mao", false), false),
            DEFAULT_MATERIAL_OBJECT
        );
    }

    /// MaterialObjectInstance::SetMaterialObject 0x004F49B0 caches the bound object's semantic (+0x74) as the
    /// instance's +0xC (0x004F4A46), which Render 0x004F5840 reads (0x004F58CE): the instance draws when that semantic
    /// has a technique, and nothing when it has none (0x004F58FD).
    #[test]
    fn set_material_object_0x004f49b0_instance_draws_by_the_bound_objects_semantic() {
        assert!(instance_draws(true));
        assert!(!instance_draws(false));
    }

    /// MaterialObjectManager::GetDefaultMaterialName 0x004F6F30: the global it returns (0x00C30918) holds
    /// "Default_Miss01.mao", the string 0x00AF2B98 the static init 0x00ACF000 copies in.
    #[test]
    fn get_default_material_name_0x004f6f30_is_default_miss01() {
        assert_eq!(DEFAULT_MATERIAL_OBJECT, "Default_Miss01.mao");
    }

    /// MaterialObjectManager::GetDefaultMaterialName 0x004F6F30: one name for every caller. SetMaterialObject
    /// 0x004F49B0 replaces any invalid object by it. When GetObject 0x004F78E0 asks again for it, `Load` 0x004F72D0
    /// looks for the name as it is, since it already ends in ".mao" (with ".xml" first).
    #[test]
    fn get_default_material_name_0x004f6f30_is_one_name_for_every_caller() {
        for name in ["a.mao", "b", "Default_Miss01.mao"] {
            assert_eq!(set_material_object(name, false), DEFAULT_MATERIAL_OBJECT);
        }
        assert_eq!(
            material_object_resource(DEFAULT_MATERIAL_OBJECT, |n| n == DEFAULT_MATERIAL_OBJECT).as_deref(),
            Some(DEFAULT_MATERIAL_OBJECT)
        );
    }

    /// Fixture: a manager holding objects (their names) by name, whose `Load` reads a name the install has a resource
    /// of (by `material_object_resource`) and that parses, recording each name it loads.
    #[derive(Default)]
    struct Manager {
        held: std::collections::HashMap<String, String>,
        resources: Vec<&'static str>,
        unparsed: Vec<&'static str>,
        loads: Vec<String>,
    }

    impl MaterialObjectManager for Manager {
        type Object = String;

        fn find(&self, name: &str) -> Option<String> {
            self.held.get(name).cloned()
        }

        fn load(&mut self, name: &str) -> Option<String> {
            self.loads.push(name.to_owned());
            let resource = material_object_resource(name, |n| self.resources.contains(&n))?;
            (!self.unparsed.iter().any(|u| *u == resource)).then_some(resource)
        }

        fn register(&mut self, name: &str, object: String) {
            self.held.insert(name.to_owned(), object);
        }
    }

    fn default_resource() -> String {
        format!("{DEFAULT_MATERIAL_OBJECT}.xml")
    }

    /// GetObject 0x004F78E0: an object held under the name (Find 0x004F7230) is given as it is, with no Load (0x004F7930
    /// jumps to 0x004F79B7).
    #[test]
    fn get_object_0x004f78e0_gives_a_held_object_without_loading() {
        let mut manager = Manager::default();
        manager.held.insert("a.mao".into(), "held".into());
        manager.resources = vec!["a.mao"];
        assert_eq!(get_object(&mut manager, "a.mao").as_deref(), Some("held"));
        assert!(manager.loads.is_empty());
    }

    /// GetObject 0x004F78E0: a name not held is loaded (0x004F793E), "X.mao.xml" before "X.mao" (Load 0x004F72D0), and
    /// the object registered (Register 0x004F7830 at 0x004F7967), so asking again does not load again.
    #[test]
    fn get_object_0x004f78e0_loads_and_registers_a_name_not_held() {
        let mut manager = Manager {
            resources: vec!["a.mao", "a.mao.xml"],
            ..Default::default()
        };
        assert_eq!(get_object(&mut manager, "a").as_deref(), Some("a.mao.xml"));
        assert_eq!(get_object(&mut manager, "a").as_deref(), Some("a.mao.xml"));
        assert_eq!(manager.loads, ["a"]);
        assert_eq!(manager.held.get("a").map(String::as_str), Some("a.mao.xml"));
    }

    /// GetObject 0x004F78E0: a name the install has no resource of is answered with the default material object,
    /// GetObject of 0x004F6F30's name (0x004F7970 to 0x004F79A1), which is registered under the default's name only.
    #[test]
    fn get_object_0x004f78e0_takes_the_default_for_a_missing_resource() {
        let mut manager = Manager {
            resources: vec!["Default_Miss01.mao.xml"],
            ..Default::default()
        };
        assert_eq!(get_object(&mut manager, "a.mao"), Some(default_resource()));
        assert_eq!(manager.loads, ["a.mao", DEFAULT_MATERIAL_OBJECT]);
        assert!(!manager.held.contains_key("a.mao"));
        assert_eq!(manager.held.get(DEFAULT_MATERIAL_OBJECT), Some(&default_resource()));
    }

    /// GetObject 0x004F78E0: a resource that is there but does not parse gives no object from Load too (0x004F7960),
    /// and is answered with the default material object the same way.
    #[test]
    fn get_object_0x004f78e0_takes_the_default_for_a_resource_that_does_not_parse() {
        let mut manager = Manager {
            resources: vec!["a.mao", "Default_Miss01.mao"],
            unparsed: vec!["a.mao"],
            ..Default::default()
        };
        assert_eq!(
            get_object(&mut manager, "a.mao").as_deref(),
            Some(DEFAULT_MATERIAL_OBJECT)
        );
    }

    /// GetObject 0x004F78E0: when the name that gave no object is the default's, compared case-insensitively
    /// (EqualsNoCase 0x004C0A50 at 0x004F797C), it is not asked again and there is no object (0x004F79B5).
    #[test]
    fn get_object_0x004f78e0_gives_none_when_the_default_does_not_load() {
        let mut manager = Manager::default();
        assert_eq!(get_object(&mut manager, "default_miss01.MAO"), None);
        assert_eq!(manager.loads, ["default_miss01.MAO"]);
        let mut manager = Manager::default();
        assert_eq!(get_object(&mut manager, "a.mao"), None);
        assert_eq!(manager.loads, ["a.mao", DEFAULT_MATERIAL_OBJECT]);
    }

    /// GetObject 0x004F78E0: a default held already is given for a name that does not load, with no Load of the
    /// default (its own GetObject finds it, 0x004F7930).
    #[test]
    fn get_object_0x004f78e0_finds_a_held_default_for_a_name_that_does_not_load() {
        let mut manager = Manager::default();
        manager.held.insert(DEFAULT_MATERIAL_OBJECT.into(), "default".into());
        assert_eq!(get_object(&mut manager, "a.mao").as_deref(), Some("default"));
        assert_eq!(manager.loads, ["a.mao"]);
    }

    /// Fixture: the declarations of (name, resource) pairs, made as `AddTextureRequest` 0x00500DF0 makes them while
    /// rendering, with "missing" as the missing texture.
    fn declared(pairs: &[(&str, &str)]) -> Vec<TextureRequest> {
        let mut requests = Vec::new();
        for (name, resource) in pairs {
            add_texture_request(&mut requests, name, resource, true, "missing");
        }
        requests
    }

    /// ApplyDeclaredTextures 0x004F6310: with a variant, a declaration binds its base + the variant + its extension
    /// (0x004F63CE to 0x004F63F1), for an lm.dds one too, and its resource's case is kept.
    #[test]
    fn apply_declared_textures_0x004f6310_binds_base_variant_extension() {
        let requests = declared(&[
            ("mml_tDiffuse", "Wall.tga"),
            ("mml_tLightmap", "LM.dds"),
            ("mml_tMask", "plain"),
        ]);
        assert_eq!(
            apply_declared_textures(&requests, "X"),
            vec![
                ("mml_tDiffuse", "WallX.tga".to_owned()),
                (LIGHTMAP_PARAMETER, "LMX.dds".to_owned()),
                ("mml_tMask", "plainX".to_owned()),
            ]
        );
    }

    /// ApplyDeclaredTextures 0x004F6310: with the empty variant, a declaration binds its substitute (0x004F63F8). An lm.dds
    /// one binds the missing texture while rendering, else DEFAULT_BLACK (`AddTextureRequest` 0x00500E98 to 0x00500EC1).
    #[test]
    fn apply_declared_textures_0x004f6310_the_empty_variant_binds_the_substitute() {
        let rendering = declared(&[("mml_tLightmap", "LM.dds")]);
        assert_eq!(
            apply_declared_textures(&rendering, ""),
            vec![(LIGHTMAP_PARAMETER, "missing".to_owned())]
        );
        let mut not_rendering = Vec::new();
        add_texture_request(&mut not_rendering, "mml_tLightmap", "lm.DDS", false, "missing");
        assert_eq!(
            apply_declared_textures(&not_rendering, ""),
            vec![(LIGHTMAP_PARAMETER, DEFAULT_BLACK.to_owned())]
        );
    }

    /// ApplyDeclaredTextures 0x004F6310: a texture that comes out empty binds nothing (0x004F6417). A declaration with
    /// no substitute binds nothing under the empty variant, though it binds under a variant.
    #[test]
    fn apply_declared_textures_0x004f6310_an_empty_texture_binds_nothing() {
        let requests = declared(&[("mml_tDiffuse", "Wall.tga")]);
        assert_eq!(apply_declared_textures(&requests, ""), vec![]);
        assert_eq!(apply_declared_textures(&requests, "X").len(), 1);
    }

    /// ApplyDeclaredTextures 0x004F6310: only a declaration named exactly "lightmap" is bound to mml_tLightmap
    /// (0x004F6431 compares with case, 0x004F643A). Another name, "Lightmap" included, is bound under itself (0x004F646C).
    #[test]
    fn apply_declared_textures_0x004f6310_lightmap_is_bound_to_mml_tlightmap() {
        let requests = declared(&[("lightmap", "a.dds"), ("Lightmap", "b.dds"), ("mml_tLightmap", "c.dds")]);
        let parameters: Vec<&str> = apply_declared_textures(&requests, "X")
            .into_iter()
            .map(|(parameter, _)| parameter)
            .collect();
        assert_eq!(parameters, [LIGHTMAP_PARAMETER, "Lightmap", "mml_tLightmap"]);
    }

    /// ApplyDeclaredTextures 0x004F6310: every declaration is visited in order (0x004F639D to 0x004F6485). One that binds
    /// nothing does not stop those after it.
    #[test]
    fn apply_declared_textures_0x004f6310_visits_every_declaration_in_order() {
        let requests = declared(&[("a", "x.dds"), ("b", "LM.dds"), ("c", "y.dds"), ("d", "lm.dds")]);
        assert_eq!(
            apply_declared_textures(&requests, ""),
            vec![("b", "missing".to_owned()), ("d", "missing".to_owned())]
        );
        let names: Vec<&str> = apply_declared_textures(&requests, "V")
            .into_iter()
            .map(|(p, _)| p)
            .collect();
        assert_eq!(names, ["a", "b", "c", "d"]);
        // No declarations: the loop is not entered (0x004F6393).
        assert_eq!(apply_declared_textures(&[], "V"), vec![]);
        assert_eq!(apply_declared_textures(&[], ""), vec![]);
    }

    /// MaterialObjectInstance::Render 0x004F5840: an instance whose fade override is applied (+0xD1) at an opacity of
    /// exactly 0 draws none of its passes (0x004F58DD to 0x004F58EA). -0 is equal to the FLDZ too.
    #[test]
    fn render_0x004f5840_draws_nothing_faded_to_exactly_zero() {
        assert!(!render(true, Some(SKIPPED_OPACITY)));
        assert!(!render(true, Some(-0.0)));
    }

    /// MaterialObjectInstance::Render 0x004F5840: a faded instance at any other opacity is drawn (0x004F58EF), a NaN
    /// included (the unordered FCOMP takes the JP at 0x004F58E6), as is one just above 0.
    #[test]
    fn render_0x004f5840_draws_a_faded_instance_at_any_other_opacity() {
        for opacity in [0.5, 1.0, f32::MIN_POSITIVE, -0.25, f32::NAN] {
            assert!(render(true, Some(opacity)), "{opacity}");
        }
    }

    /// MaterialObjectInstance::Render 0x004F5840: with the override not applied (+0xD1 clear, 0x004F58D1) the opacity
    /// is not looked at, 0 included. An applied one with no opacity parameter (+0xDC null, 0x004F58DB) is drawn too.
    #[test]
    fn render_0x004f5840_draws_an_instance_not_faded_or_with_no_opacity() {
        assert!(render(false, Some(SKIPPED_OPACITY)));
        assert!(render(false, None));
        assert!(render(false, Some(0.5)));
        assert!(render(true, None));
    }

    /// MaterialObjectInstance::Render 0x004F5840: an instance whose semantic is null draws nothing (0x004F58FD), whatever
    /// its fade says: the semantic and the fade must both allow the draw.
    #[test]
    fn render_0x004f5840_draws_nothing_with_no_semantic() {
        for (semantic, applied, opacity) in [(false, false, None), (false, true, Some(0.5))] {
            assert!(!(instance_draws(semantic) && render(applied, opacity)));
        }
        assert!(instance_draws(true) && render(true, Some(0.5)));
    }

    /// MaterialObjectInstance::ApplyPassParameters 0x004F3340 (the pass block's choice by index, 0x004F334F with no block vector and
    /// 0x004F335F with an index past it, is the exe's own storage: values are returned here, not written into a block): nothing is applied while the instance is not enabled
    /// (0x004F3347); a request is given the instance's own value (0x004F339A, 0x004F3050) and the object's only where the
    /// instance has none (0x004F33A1, 0x004FF7A0); a request neither has is left out; an empty pass applies nothing
    /// (0x004F3392) and the loop ends after the last request (0x004F33BB).
    #[test]
    fn apply_pass_parameters_0x004f3340_the_instance_value_wins_over_the_objects() {
        let requests = ["tint", "gloss", "glow"];
        let instance = |r: &&str| (*r == "tint").then_some("1 0 0 1");
        let object = |r: &&str| match *r {
            "tint" => Some("0 0 1 1"),
            "gloss" => Some("0.5"),
            _ => None,
        };
        assert!(apply_pass_parameters(false, &requests, instance, object).is_empty());
        let given = apply_pass_parameters(true, &requests, instance, object);
        assert_eq!(given, [(&"tint", "1 0 0 1"), (&"gloss", "0.5")]);
        let none: [&str; 0] = [];
        assert!(apply_pass_parameters(true, &none, instance, object).is_empty());
    }

    /// MaterialObjectManager::Load 0x004F72D0: a name of fewer than 4 characters is always given ".mao" (JBE at
    /// 0x004F735C): "ab" is "ab.mao", and "mao" (3 characters, not ".mao") is "mao.mao". The empty name is ".mao".
    #[test]
    fn load_0x004f72d0_gives_a_short_name_mao() {
        let any = |_: &str| true;
        assert_eq!(
            material_object_resource("ab", |n| n == "ab.mao").as_deref(),
            Some("ab.mao")
        );
        assert_eq!(material_object_resource("mao", any).as_deref(), Some("mao.mao.xml"));
        assert_eq!(material_object_resource("", |n| n == ".mao").as_deref(), Some(".mao"));
    }

    /// MaterialObjectManager::Load 0x004F72D0: a name ending in ".mao" in any case (EqualsNoCase at 0x004F7388) is kept
    /// as written, its case too. Any other is given ".mao" (0x004F7391), one that ends in "mao" without the dot included.
    /// A name of exactly ".mao" (4 characters) is kept.
    #[test]
    fn load_0x004f72d0_keeps_a_mao_name_in_any_case_and_extends_any_other() {
        let only = |wanted: &'static str| move |n: &str| n == wanted;
        assert_eq!(
            material_object_resource("FVI_WALL.MAO", only("FVI_WALL.MAO")).as_deref(),
            Some("FVI_WALL.MAO")
        );
        assert_eq!(
            material_object_resource("a.Mao", only("a.Mao")).as_deref(),
            Some("a.Mao")
        );
        assert_eq!(
            material_object_resource("wallmao", only("wallmao.mao")).as_deref(),
            Some("wallmao.mao")
        );
        assert_eq!(
            material_object_resource("a.mat", only("a.mat.mao")).as_deref(),
            Some("a.mat.mao")
        );
        assert_eq!(material_object_resource(".mao", only(".mao")).as_deref(), Some(".mao"));
    }

    /// MaterialObjectManager::Load 0x004F72D0 reads "X.mao.xml" before "X.mao" (0x004F7470, 0x004F7485): where both
    /// exist the .xml one is read, and the plain one only where the .xml one is not found.
    #[test]
    fn load_0x004f72d0_looks_for_the_xml_copy_before_the_plain_one() {
        let both = |n: &str| matches!(n, "fvi_wall.mao.xml" | "fvi_wall.mao");
        assert_eq!(
            material_object_resource("fvi_wall", both).as_deref(),
            Some("fvi_wall.mao.xml")
        );
        assert_eq!(
            material_object_resource("fvi_wall.mao", both).as_deref(),
            Some("fvi_wall.mao.xml")
        );
        let plain = |n: &str| n == "fvi_wall.mao";
        assert_eq!(
            material_object_resource("fvi_wall", plain).as_deref(),
            Some("fvi_wall.mao")
        );
        let xml = |n: &str| n == "fvi_wall.mao.xml";
        assert_eq!(
            material_object_resource("fvi_wall", xml).as_deref(),
            Some("fvi_wall.mao.xml")
        );
    }

    /// 0x004F72D0 neither resource found (0x004F74FF): nothing is read, the object is null and `GetObject` takes the default.
    #[test]
    fn load_0x004f72d0_finds_nothing_when_neither_resource_exists() {
        assert_eq!(material_object_resource("fvi_wall", |_| false), None);
    }

    /// HasFloatParameter (0x004FF3F0): a name the float table holds, written as stored, is found (the found byte
    /// MapTryFind 0x004F2F00 sets at 0x004F2F4B, returned at 0x004FF420).
    #[test]
    fn has_float_parameter_0x004ff3f0_finds_a_name_the_table_holds() {
        let table = ["mml_fA", "mml_fB"];
        assert!(has_float_parameter(table, "mml_fA"));
        assert!(has_float_parameter(table, "mml_fB"));
    }

    /// 0x004F2F26, 0x004F2F49: the found byte is cleared and stays so where find gives the table's end: a name the
    /// table lacks is not found, and none is in an empty table.
    #[test]
    fn has_float_parameter_0x004ff3f0_finds_no_name_the_table_lacks() {
        assert!(!has_float_parameter(["mml_fA"], "mml_fC"));
        assert!(!has_float_parameter(["mml_fA"], ""));
        assert!(!has_float_parameter([], "mml_fA"));
    }

    /// GetOrAddId (0x00506D40) finds the id by the characters as written (`Crc32Wide` 0x004CA9A0 of them, the compare
    /// at 0x00A28C50): a name differing from a held one only in case is another name.
    #[test]
    fn has_float_parameter_0x004ff3f0_matches_the_name_as_written() {
        let table = ["mml_fA"];
        assert!(!has_float_parameter(table, "mml_fa"));
        assert!(!has_float_parameter(table, "MML_FA"));
        assert!(has_float_parameter(table, "mml_fA"));
    }
}

#[cfg(test)]
mod apply_material_params_tests {
    use super::{ParameterKind, Parameters, apply_material_params};

    fn key(kind: ParameterKind, name: &str) -> (ParameterKind, String) {
        (kind, name.to_owned())
    }

    /// A node's object with one parameter of each kind.
    fn node() -> Parameters<&'static str> {
        Parameters::from([
            (key(ParameterKind::Texture, "diffuse"), "skin"),
            (key(ParameterKind::Vector4Array, "tints"), "ten vectors"),
            (key(ParameterKind::Vector4, "colour"), "one vector"),
            (key(ParameterKind::Float, "rim"), "2.5"),
        ])
    }

    #[test]
    fn a_node_without_a_material_object_changes_nothing() {
        let had = Parameters::from([(key(ParameterKind::Float, "rim"), "1")]);
        for remove in [false, true] {
            let mut instance = had.clone();
            apply_material_params(None, Some(&mut instance), remove);
            assert_eq!(instance, had);
        }
    }

    #[test]
    fn no_instance_is_no_work() {
        let node = node();
        for remove in [false, true] {
            apply_material_params(Some(&node), None, remove);
        }
        assert_eq!(node.len(), 4);
    }

    #[test]
    fn every_parameter_of_the_node_is_set_by_kind_and_name() {
        let mut instance = Parameters::new();
        apply_material_params(Some(&node()), Some(&mut instance), false);
        assert_eq!(instance, node());
    }

    #[test]
    fn a_set_replaces_what_the_instance_had() {
        let mut instance = Parameters::from([
            (key(ParameterKind::Texture, "diffuse"), "old skin"),
            (key(ParameterKind::Float, "rim"), "1"),
        ]);
        apply_material_params(Some(&node()), Some(&mut instance), false);
        assert_eq!(instance[&key(ParameterKind::Texture, "diffuse")], "skin");
        assert_eq!(instance[&key(ParameterKind::Float, "rim")], "2.5");
    }

    #[test]
    fn a_remove_takes_off_every_parameter_of_the_node() {
        let mut instance = node();
        apply_material_params(Some(&node()), Some(&mut instance), true);
        assert!(instance.is_empty());
        // One the instance does not have is no harm.
        apply_material_params(Some(&node()), Some(&mut instance), true);
        assert!(instance.is_empty());
    }

    #[test]
    fn other_names_stay_on_set_and_on_remove() {
        let other = key(ParameterKind::Float, "opacity");
        for remove in [false, true] {
            let mut instance = Parameters::from([(other.clone(), "0.5")]);
            apply_material_params(Some(&node()), Some(&mut instance), remove);
            assert_eq!(instance[&other], "0.5");
            assert_eq!(instance.len(), if remove { 1 } else { 5 });
        }
    }

    #[test]
    fn a_kind_does_not_touch_the_same_name_in_another_kind() {
        // The node's "colour" is a Vector4; the instance's "colour" array is another parameter.
        let array = key(ParameterKind::Vector4Array, "colour");
        for remove in [false, true] {
            let mut instance = Parameters::from([(array.clone(), "its own array")]);
            apply_material_params(Some(&node()), Some(&mut instance), remove);
            assert_eq!(instance[&array], "its own array");
            assert_eq!(instance.contains_key(&key(ParameterKind::Vector4, "colour")), !remove);
        }
    }

    #[test]
    fn a_morph_put_on_and_taken_off_leaves_the_instance_as_it_was() {
        // ObjectNodeMesh::ApplyMorph (0x0055B540) sets with modes 0 and 1 and removes with mode 2.
        let had = Parameters::from([(key(ParameterKind::Float, "opacity"), "0.5")]);
        let mut instance = had.clone();
        apply_material_params(Some(&node()), Some(&mut instance), false);
        apply_material_params(Some(&node()), Some(&mut instance), true);
        assert_eq!(instance, had);
    }
}

/// A material object's Vector4 array table (+0x90) as `Map<unsigned_int, ECDynArray<VectorUA4f>>::insert(hint, value)`
/// (0x00502060) keeps it: one entry per parameter, in ascending key order, the hint only sparing the search.
#[cfg(test)]
mod vector4_array_insert_tests {
    use super::{ParameterKind, Parameters};

    fn key(name: &str) -> (ParameterKind, String) {
        (ParameterKind::Vector4Array, name.to_owned())
    }

    fn array(x: f32) -> Vec<[f32; 4]> {
        vec![[x, x, x, x]]
    }

    /// 0x0050207F (empty map), 0x005020C8 (before the first), 0x0050210D (after the last), 0x00502155 to 0x005021E4
    /// (beside the hint), 0x005021FD (anywhere else): a key the map lacks is added with its value, and the entry
    /// answered is that key's.
    #[test]
    fn a_missing_key_is_added_with_its_value_wherever_it_falls() {
        let mut table: Parameters<Vec<[f32; 4]>> = Parameters::new();
        for (name, x) in [("m", 1.0), ("c", 2.0), ("x", 3.0), ("f", 4.0), ("p", 5.0)] {
            let entry = table.entry(key(name)).or_insert_with(|| array(x));
            assert_eq!(*entry, array(x));
        }
        assert_eq!(table.len(), 5);
        for (name, x) in [("m", 1.0), ("c", 2.0), ("x", 3.0), ("f", 4.0), ("p", 5.0)] {
            assert_eq!(table[&key(name)], array(x));
        }
    }

    /// 0x00502120, 0x0050213C, 0x0050217D, 0x005021B6: the key is linked beside the hint only where that keeps the order,
    /// so the table is in ascending key order whatever order its keys came in.
    #[test]
    fn the_table_stays_in_ascending_key_order() {
        let mut table: Parameters<Vec<[f32; 4]>> = Parameters::new();
        for (x, name) in ["d", "a", "e", "b", "c"].into_iter().enumerate() {
            table.entry(key(name)).or_insert_with(|| array(x as f32));
        }
        let names: Vec<&str> = table.keys().map(|(_, name)| name.as_str()).collect();
        assert_eq!(names, ["a", "b", "c", "d", "e"]);
    }

    /// The JNCs at 0x005020B7, 0x005020FC, 0x0050213F, 0x00502180 and 0x005021B9 let an equal key reach the plain insert
    /// (0x00501E40), which answers the entry already there: no second entry, its value untouched.
    #[test]
    fn a_held_key_keeps_its_entry_and_value() {
        let mut table = Parameters::from([(key("a"), array(1.0)), (key("b"), array(2.0))]);
        let entry = table.entry(key("b")).or_insert_with(|| array(9.0));
        assert_eq!(*entry, array(2.0));
        assert_eq!(table.len(), 2);
        assert_eq!(table[&key("b")], array(2.0));
    }

    /// `operator[]` (0x00502610) inserts an empty array only for a key it did not find, and
    /// `SetVector4ArrayParameter` (0x00502770) then assigns the given array to the entry answered: a set name's array is
    /// replaced, a new name's added, the others left.
    #[test]
    fn set_vector4_array_parameter_replaces_a_held_array_through_the_entry() {
        let mut table = Parameters::from([(key("a"), array(1.0)), (key("b"), array(2.0))]);
        *table.entry(key("b")).or_default() = array(7.0);
        *table.entry(key("c")).or_default() = array(8.0);
        assert_eq!(table.len(), 3);
        assert_eq!(table[&key("a")], array(1.0));
        assert_eq!(table[&key("b")], array(7.0));
        assert_eq!(table[&key("c")], array(8.0));
    }
}

#[cfg(test)]
mod apply_morph_tests {
    use super::{MORPH_MODE_APPLY, MORPH_MODE_PARAMETERS, MORPH_MODE_REMOVE, ParameterKind, Parameters, apply_morph};

    fn key(name: &str) -> (ParameterKind, String) {
        (ParameterKind::Float, name.to_owned())
    }

    fn node() -> Parameters<&'static str> {
        Parameters::from([(key("rim"), "2.5")])
    }

    fn had() -> Parameters<&'static str> {
        Parameters::from([(key("opacity"), "0.5")])
    }

    const MODES: [i32; 3] = [MORPH_MODE_APPLY, MORPH_MODE_PARAMETERS, MORPH_MODE_REMOVE];

    #[test]
    fn a_mesh_node_without_a_chunk_takes_nothing() {
        for mode in MODES {
            let mut instance = Parameters::from([(key("rim"), "1")]);
            assert!(!apply_morph(
                false,
                Some(&node()),
                true,
                Some(&mut instance),
                false,
                mode
            ));
            assert_eq!(instance[&key("rim")], "1");
        }
    }

    #[test]
    fn mode_0_sets_the_parameters() {
        let mut instance = had();
        apply_morph(true, Some(&node()), true, Some(&mut instance), false, MORPH_MODE_APPLY);
        assert_eq!(instance[&key("rim")], "2.5");
        assert_eq!(instance[&key("opacity")], "0.5");
    }

    #[test]
    fn mode_1_sets_the_parameters_and_never_takes_vertices() {
        let mut instance = had();
        assert!(!apply_morph(
            true,
            Some(&node()),
            true,
            Some(&mut instance),
            false,
            MORPH_MODE_PARAMETERS
        ));
        assert_eq!(instance[&key("rim")], "2.5");
    }

    #[test]
    fn mode_2_takes_the_parameters_off() {
        let mut instance = had();
        instance.insert(key("rim"), "2.5");
        apply_morph(true, Some(&node()), true, Some(&mut instance), false, MORPH_MODE_REMOVE);
        assert_eq!(instance, had());
    }

    #[test]
    fn modes_0_and_2_take_vertices_only_where_the_morph_has_some_and_the_byte_is_clear() {
        for mode in [MORPH_MODE_APPLY, MORPH_MODE_REMOVE] {
            for (has_vertices, skip) in [(true, false), (true, true), (false, false), (false, true)] {
                let mut instance = had();
                let takes = apply_morph(true, Some(&node()), has_vertices, Some(&mut instance), skip, mode);
                assert_eq!(takes, has_vertices && !skip, "mode {mode}, {has_vertices}, {skip}");
            }
        }
    }

    #[test]
    fn another_mode_does_nothing() {
        for mode in [-1, 3, 7] {
            let mut instance = had();
            assert!(!apply_morph(
                true,
                Some(&node()),
                true,
                Some(&mut instance),
                false,
                mode
            ));
            assert_eq!(instance, had());
        }
    }

    #[test]
    fn a_node_the_morph_does_not_have_changes_nothing() {
        for mode in MODES {
            let mut instance = had();
            assert!(!apply_morph(true, None, false, Some(&mut instance), false, mode));
            assert_eq!(instance, had());
        }
    }

    #[test]
    fn a_morph_put_on_in_mode_0_and_off_in_mode_2_leaves_the_instance_as_it_was() {
        let mut instance = had();
        apply_morph(true, Some(&node()), false, Some(&mut instance), false, MORPH_MODE_APPLY);
        apply_morph(
            true,
            Some(&node()),
            false,
            Some(&mut instance),
            false,
            MORPH_MODE_REMOVE,
        );
        assert_eq!(instance, had());
    }

    #[test]
    fn no_instance_still_answers_the_vertices() {
        // The instance's absence is ApplyMaterialParams's business (0x005696F6); the vertices are still taken.
        assert!(apply_morph(true, Some(&node()), true, None, false, MORPH_MODE_APPLY));
    }
}

#[cfg(test)]
mod order_tests {
    use super::*;

    fn groups() -> Vec<String> {
        ["SkyDome", "WaterPlanes", "TransparentGeometry", "Overlay"]
            .map(String::from)
            .to_vec()
    }

    /// A group sorts by its distance in groups from TransparentGeometry, before it or after; a material no group takes
    /// takes no bias.
    #[test]
    fn an_earlier_group_is_biased_by_its_distance_from_the_transparent_geometry() {
        let groups = groups();
        assert_eq!(order_bias(&groups, Some(0)), -2.0 * GROUP_STEP);
        assert_eq!(order_bias(&groups, Some(1)), -GROUP_STEP);
        assert_eq!(order_bias(&groups, Some(2)), 0.0);
        assert_eq!(order_bias(&groups, Some(3)), GROUP_STEP);
        assert_eq!(order_bias(&groups, None), 0.0);
        assert_eq!(order_bias(&[], Some(0)), 0.0);
    }
}

#[cfg(test)]
mod character_shader_tests {
    use super::*;

    /// The install's character pixel shaders by family: every Ch1 and Ch2 name with its tint, `alph` and `em` parts.
    #[test]
    fn the_character_shaders_are_told_apart() {
        for (name, variant, emissive, alpha) in [
            ("ch1armtnt.psh", 0, false, false),
            ("ch2alphemarmtnt.psh", 0, true, true),
            ("ch1notnt.psh", 1, false, false),
            ("ch1alphemnotnt.psh", 1, true, true),
            ("ch1.psh", 5, false, false),
            ("ch1em.psh", 5, true, false),
            ("ch2alphem.psh", 5, true, true),
            ("ch1multnt.psh", MULTNT_VARIANT, false, false),
            ("ch1alphmultnt.psh", MULTNT_VARIANT, false, true),
            ("ch2emmultnt.psh", MULTNT_VARIANT, true, false),
            ("ch1alphemmultnt.psh", MULTNT_VARIANT, true, true),
        ] {
            assert_eq!(character_variant(name), Some(variant), "{name}");
            assert_eq!(character_emissive(name), emissive, "{name}");
            assert_eq!(writes_decal_alpha(name), alpha, "{name}");
        }
        assert_eq!(character_variant("ch1multnt_vl.psh"), None);
        assert_eq!(character_variant("eye0.psh"), None);
    }
}
