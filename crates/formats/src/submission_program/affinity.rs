/// Number of draw categories a material may belong to.
pub const CATEGORY_COUNT: usize = 38;

/// The 38 draw categories in the engine's order: category `i` is bit `i` of a node's 64-bit class mask (`0x004F6660`).
pub const CATEGORY_NAMES: [&str; CATEGORY_COUNT] = [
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

/// Returns the 38 draw category names in the engine's order.
pub const fn category_names() -> &'static [&'static str; CATEGORY_COUNT] {
    &CATEGORY_NAMES
}

/// Returns the bit mask of a category named as the file writes it (case-insensitive), or `None` if unknown.
pub fn category_mask(name: &str) -> Option<u64> {
    for (i, &cat) in CATEGORY_NAMES.iter().enumerate() {
        if name.eq_ignore_ascii_case(cat) {
            return Some(1u64 << i);
        }
    }
    None
}

/// Bits of a node's render-modifier attributes (`0x00472670`, case-insensitive names): what `attribute` directives name.
pub mod attribute {
    pub const OCCLUDER: u32 = 0x1;
    pub const CUTOUT: u32 = 0x2;
    pub const TOOLS_WIREFRAME: u32 = 0x4;
    pub const FADEOUT_OBJECT: u32 = 0x10;
    pub const FADEOUT_PRE_EMITTER: u32 = 0x80000;
    pub const LOD_FADE: u32 = 0x20;
    pub const TRANSPARENT: u32 = 0x40;
    pub const NO_DEPTH_TEST: u32 = 0x80;
    pub const HIDDEN: u32 = 0x400;
    pub const SORTED_EMITTER: u32 = 0x8000;
    pub const INVISIBLE_CASTER: u32 = 0x10000;
    pub const UNSUPPORTED_CASTER: u32 = 0x20000;
    pub const IGNORE_DISTORTION: u32 = 0x40000;
}

const ATTRIBUTE_NAMES: [(&str, u32); 13] = [
    ("occluder", attribute::OCCLUDER),
    ("cutout", attribute::CUTOUT),
    ("toolswireframe", attribute::TOOLS_WIREFRAME),
    ("fadeoutobject", attribute::FADEOUT_OBJECT),
    ("fadeoutpreemitter", attribute::FADEOUT_PRE_EMITTER),
    ("LODFade", attribute::LOD_FADE),
    ("transparent", attribute::TRANSPARENT),
    ("noDepthTest", attribute::NO_DEPTH_TEST),
    ("hidden", attribute::HIDDEN),
    ("sorted_emitter", attribute::SORTED_EMITTER),
    ("invisiblecaster", attribute::INVISIBLE_CASTER),
    ("unsupportedcaster", attribute::UNSUPPORTED_CASTER),
    ("ignore_distortion", attribute::IGNORE_DISTORTION),
];

/// Returns the bit of an attribute named as the file writes it (case-insensitive), or `None`.
pub fn attribute_bit(name: &str) -> Option<u32> {
    ATTRIBUTE_NAMES
        .iter()
        .find(|(n, _)| name.eq_ignore_ascii_case(n))
        .map(|(_, bit)| *bit)
}

/// The kind of an affinity directive, as `Renderer::CreateAffinityDirective` (`0x0046E770`) numbers them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum DirectiveKind {
    /// `all`: takes everything.
    #[default]
    Always = 0,
    /// `class <category>`: the node's class mask meets the mask.
    Class = 1,
    /// `attribute <name>`: the node's attribute bits meet the mask.
    Attribute = 2,
    /// `material <name>`: the node's material is of that name.
    MaterialName = 3,
    /// `semantic <name>`: the node's material is of that semantic.
    SemanticName = 4,
    /// The material has that semantic among its own; no keyword makes it.
    IncludesSemantic = 5,
    /// The node casts no shadow; no keyword makes it.
    NoShadowCast = 6,
    /// `shadowcaster <n>`: the node is in shadow partition `n`.
    ShadowCaster = 7,
    /// `invisibleshadowcaster <n>`: in partition `n` and of the `invisiblecaster` attribute.
    InvisibleShadowCaster = 8,
    /// `supportsmultipass true|false`: the node's multipass support is that.
    MultiPass = 9,
}

/// One affinity directive. Only the fields of its kind mean anything.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Directive {
    pub kind: DirectiveKind,
    /// `Class`: the OR of the categories named.
    pub categories: u64,
    /// `Attribute`: the OR of the attributes named; `ShadowCaster` kinds: the partitions' mask.
    pub bits: u32,
    /// `MaterialName`, `SemanticName`, `IncludesSemantic`.
    pub name: String,
    /// `MultiPass`: what the node's support must be.
    pub flag: bool,
}

/// The renderable a program sorts, as the directives look at it (`0x0046E2F0` to `0x0046E9FA`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    /// Its material's class mask; the OR of the categories it is of.
    pub categories: u64,
    /// Render-modifier attribute bits.
    pub attributes: u32,
    /// The material's name.
    pub material: String,
    /// The semantic the material is drawn with.
    pub semantic: String,
    /// Every semantic the material has (`IncludesSemantic` only).
    pub semantics: Vec<String>,
    /// Shadow partitions it falls in, one bit each.
    pub partitions: u32,
    pub casts_shadow: bool,
    pub supports_multipass: bool,
    /// `false`: a node with no material object; no class takes it (`0x00470920`).
    pub has_material: bool,
}

impl Default for Node {
    fn default() -> Self {
        Self {
            categories: 0,
            attributes: 0,
            material: String::new(),
            semantic: String::new(),
            semantics: Vec::new(),
            partitions: 0,
            casts_shadow: true,
            supports_multipass: true,
            has_material: true,
        }
    }
}

/// Returns whether a directive takes a node.
pub fn matches(directive: &Directive, node: &Node) -> bool {
    match directive.kind {
        DirectiveKind::Always => true,
        DirectiveKind::Class => node.has_material && (node.categories & directive.categories) != 0,
        DirectiveKind::Attribute => (node.attributes & directive.bits) != 0,
        DirectiveKind::MaterialName => node.has_material && node.material.eq_ignore_ascii_case(&directive.name),
        DirectiveKind::SemanticName => node.has_material && node.semantic.eq_ignore_ascii_case(&directive.name),
        DirectiveKind::IncludesSemantic => {
            node.has_material && node.semantics.iter().any(|s| s.eq_ignore_ascii_case(&directive.name))
        }
        DirectiveKind::NoShadowCast => !node.casts_shadow,
        DirectiveKind::ShadowCaster => (directive.bits & node.partitions) != 0,
        DirectiveKind::InvisibleShadowCaster => {
            (directive.bits & node.partitions) != 0 && (node.attributes & attribute::INVISIBLE_CASTER) != 0
        }
        DirectiveKind::MultiPass => node.supports_multipass == directive.flag,
    }
}
