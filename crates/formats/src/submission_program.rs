//! The renderer's draw-order program (`.sub.xml`, e.g. `dadefaultsub` in `packages/core/data/subqueuefiles.erf`) and
//! the engine's rule for which of its groups takes a renderable: a list of groups in the file's order, each group a
//! list of classes and a list of exclusions, each class a set of includes (affinity directives) and how to draw what
//! they take.
//!
//! Sources: DAOLib's reading (`src/dao/core/SubmissionProgram.h`, `SubmissionProgram.cpp`), and the GOG executable
//! (`SQProgramBuilderXML2`, `0x00472800` to `0x00474000`; `Renderer::SubmissionGroup::Classify`, `0x0046EF40`).

use crate::tags;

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

/// How a class draws what it takes: its mode (`render`), `0..=4` in the engine (`0x0046EAA0`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum RenderMode {
    Disabled = 0,
    Batched = 1,
    Pass = 2,
    Multipass = 3,
    #[default]
    Plain = 4,
}

/// The operations a class runs, as `Renderer::ISubmissionOperation::Create` (`0x004718E0`) numbers them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum OperationType {
    DistanceSortNearest = 0,
    DistanceSortFarthest = 1,
    #[default]
    MaterialSort = 2,
    SemanticOverride = 3,
    MaterialOverride = 4,
    EventTrigger = 5,
    EffectStage = 6,
    StartPartition = 7,
    StopPartition = 8,
    BlurPartition = 9,
    BindBackbuffer = 10,
    ResetInvisibleCasters = 11,
    RenderFadedSpeedTrees = 12,
}

/// When an operation runs (`0x00472370`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum OperationWhen {
    #[default]
    Before = 0,
    PerObject = 1,
    After = 2,
}

/// One operation of a class, in the order the file's lines made them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Operation {
    pub op_type: OperationType,
    pub when: OperationWhen,
    /// A partition number, or a trigger's event number (see [`trigger_event`]).
    pub number: i32,
    pub first: String,
    pub second: String,
}

/// Returns the frame-buffer effect event a `trigger` names, `0..=10`, or `-1` for an unknown word (`0x00455980`).
pub fn trigger_event(name: &str) -> i32 {
    const EVENTS: [(&str, i32); 12] = [
        ("start", 0),
        ("stop", 1),
        ("beginframe", 2),
        ("endframe", 3),
        ("staticgeomstart", 5),
        ("staticgeom_start", 5),
        ("staticgeomend", 6),
        ("staticgeom_end", 6),
        ("motiongeometrystart", 7),
        ("motiongeometryend", 8),
        ("distortionmaskend", 9),
        ("userdefined", 10),
    ];
    for (event_name, number) in EVENTS {
        if name.eq_ignore_ascii_case(event_name) {
            return number;
        }
    }
    -1
}

/// What a class needs before it is drawn (`requires`, `0x0046F680`). A second `requires` replaces the first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Gate {
    #[default]
    None,
    ShadowsEnabled,
    FbEffects,
}

/// A submission class inside a [`Group`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Class {
    /// `in <name>` or `select <name>`; empty for the group's first, unnamed class.
    pub name: String,
    /// Directives of the same mergeable kind are merged by ORing their masks.
    pub includes: Vec<Directive>,
    /// `keep copy`: a node it takes goes on to the next class and group.
    pub keep_copy: bool,
    /// `forcedraw`.
    pub force_draw: bool,
    pub mode: RenderMode,
    /// `render pass <n>`'s `n`.
    pub pass: i32,
    pub gate: Gate,
    pub operations: Vec<Operation>,
}

impl Class {
    /// Returns the operations that run at a given time, in order.
    pub fn operations_at(&self, when: OperationWhen) -> Vec<&Operation> {
        self.operations.iter().filter(|op| op.when == when).collect()
    }

    /// Returns whether any include was given.
    pub fn has_includes(&self) -> bool {
        !self.includes.is_empty()
    }

    /// Returns whether the class takes the node: it has a material and any include matches (`0x00470920`).
    pub fn accepts(&self, node: &Node) -> bool {
        node.has_material && self.includes.iter().any(|d| matches(d, node))
    }
}

/// Where a node went: the group and class indices into the program's and the group's lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Placement {
    pub group: usize,
    pub cls: usize,
}

/// A submission group of a [`Program`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Group {
    /// The element's `id`; empty where it has none.
    pub id: String,
    /// In the file's order.
    pub classes: Vec<Class>,
    /// `exclude` and `except`, whatever class they came after, merged by kind.
    pub exclusions: Vec<Directive>,
}

impl Group {
    /// Returns whether any class in this group has an include.
    pub fn has_includes(&self) -> bool {
        self.classes.iter().any(Class::has_includes)
    }

    /// Offers a node to the group (`0x0046EF40`): refused whole if any exclusion matches; else each class in order
    /// takes it if it accepts, and a class that does not keep a copy ends the search. Appends the classes that took it
    /// to `into` as `Placement { group: group_index, cls }`.
    ///
    /// Returns `true` if the group claimed the node (some class took it and the last to take it kept no copy).
    pub fn classify(&self, node: &Node, group_index: usize, into: &mut Vec<Placement>) -> bool {
        if self.exclusions.iter().any(|d| matches(d, node)) {
            return false;
        }
        for (i, class) in self.classes.iter().enumerate() {
            if class.accepts(node) {
                into.push(Placement {
                    group: group_index,
                    cls: i,
                });
                if !class.keep_copy {
                    return true;
                }
            }
        }
        false
    }
}

/// A whole submission program: its groups in the file's order, which is the order they are drawn in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Program {
    /// The `SubmissionInstruction`'s `id`.
    pub id: String,
    pub groups: Vec<Group>,
}

impl Program {
    /// Offers a node to each group in order until one claims it (`0x0046CB64`). Returns every class it was put in,
    /// in order.
    pub fn classify(&self, node: &Node) -> Vec<Placement> {
        let mut placed = Vec::new();
        for (i, group) in self.groups.iter().enumerate() {
            if group.classify(node, i, &mut placed) {
                break;
            }
        }
        placed
    }
}

/// A program as the engine ends up with it: the file's, or [`fallback`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loaded {
    pub program: Program,
    /// `true` when the file was missing or bad and `program` is [`fallback`].
    pub fell_back: bool,
}

fn to_int(text: &str) -> i32 {
    let b = text.as_bytes();
    let mut at = 0;
    while at < b.len() && tags::space(b[at]) {
        at += 1;
    }
    let mut negative = false;
    if at < b.len() && (b[at] == b'-' || b[at] == b'+') {
        negative = b[at] == b'-';
        at += 1;
    }
    let mut value: i32 = 0;
    while at < b.len() && b[at].is_ascii_digit() {
        value = value.wrapping_mul(10).wrapping_add(i32::from(b[at] - b'0'));
        at += 1;
    }
    if negative { value.wrapping_neg() } else { value }
}

fn partition_mask(partition: i32) -> u32 {
    if partition == -1 {
        0xFFFF_FFFF
    } else {
        1u32 << ((partition as u32) & 31)
    }
}

fn can_merge(kind: DirectiveKind) -> bool {
    matches!(
        kind,
        DirectiveKind::Always
            | DirectiveKind::Class
            | DirectiveKind::Attribute
            | DirectiveKind::NoShadowCast
            | DirectiveKind::ShadowCaster
    )
}

fn add_directive(list: &mut Vec<Directive>, directive: Directive) {
    if can_merge(directive.kind) {
        for present in list.iter_mut() {
            if present.kind == directive.kind {
                present.categories |= directive.categories;
                present.bits |= directive.bits;
                return;
            }
        }
    }
    list.push(directive);
}

fn words(piece: &str) -> Vec<&str> {
    piece.split([' ', '\t']).filter(|w| !w.is_empty()).collect()
}

fn pieces(line: &str) -> Vec<&str> {
    const MAX_PIECES: usize = 16;
    let line = line.split('#').next().unwrap_or(line);
    let mut out = Vec::new();
    for part in line.split(',') {
        if out.len() >= MAX_PIECES {
            break;
        }
        let piece = part.trim_start_matches([' ', '\t']);
        if !piece.is_empty() {
            out.push(piece);
        }
    }
    out
}

#[derive(Default)]
struct Builder {
    program: Program,
    open: bool,
    cls: Option<usize>,
    last: String,
    failed: bool,
}

impl Builder {
    fn open_instruction(&mut self, tag: &str) {
        self.program.id = tags::attribute(tag, "id").unwrap_or_default();
    }

    fn open_group(&mut self, tag: &str, directly_inside: bool) {
        if !directly_inside || self.open {
            self.failed = true;
            return;
        }
        self.open = true;
        self.cls = None;
        self.last.clear();
        self.program.groups.push(Group {
            id: tags::attribute(tag, "id").unwrap_or_default(),
            classes: Vec::new(),
            exclusions: Vec::new(),
        });
    }

    fn close_group(&mut self) {
        self.open = false;
        self.cls = None;
    }

    fn text(&mut self, text: &str) {
        if !self.open {
            return;
        }
        for line in text.split('\n') {
            self.chunk(line);
        }
    }

    fn current_group(&mut self) -> &mut Group {
        self.program.groups.last_mut().expect("group is open")
    }

    fn chunk(&mut self, mut line: &str) {
        const LONGEST: usize = 255;
        while let Some(&first) = line.as_bytes().first()
            && tags::space(first)
        {
            line = &line[1..];
        }
        line = line.trim_end_matches('\r');
        if line.len() > LONGEST {
            self.failed = true;
            return;
        }
        let unescaped = tags::unescape(line);
        for piece in pieces(&unescaped) {
            self.statement(&words(piece));
            if self.failed {
                return;
            }
        }
    }

    fn select_class(&mut self, name: &str) -> &mut Class {
        let cls = &mut self.cls;
        let group = self.program.groups.last_mut().expect("group is open");
        if name.is_empty() {
            let idx = if let Some(i) = *cls {
                i
            } else {
                group.classes.push(Class::default());
                let i = group.classes.len() - 1;
                *cls = Some(i);
                i
            };
            return &mut group.classes[idx];
        }
        if let Some(i) = group.classes.iter().position(|c| c.name.eq_ignore_ascii_case(name)) {
            *cls = Some(i);
            &mut group.classes[i]
        } else {
            group.classes.push(Class {
                name: name.to_owned(),
                ..Class::default()
            });
            let i = group.classes.len() - 1;
            *cls = Some(i);
            &mut group.classes[i]
        }
    }

    fn statement(&mut self, words: &[&str]) {
        let Some(&first) = words.first() else {
            return;
        };
        let word = first.to_ascii_lowercase();
        let rest = &words[1..];
        match word.as_str() {
            "include" => self.include(rest),
            "exclude" | "except" => self.exclude(rest),
            "force" => self.force(rest),
            "trigger" => self.trigger(rest),
            "effect" => self.effect(rest),
            "requires" => self.requires(rest),
            "shadows" => self.shadows(rest),
            "speedtree" => {
                if rest
                    .first()
                    .is_none_or(|w| !w.eq_ignore_ascii_case("renderAllFadedTrees"))
                {
                    self.failed = true;
                    return;
                }
                self.add_op(OperationType::RenderFadedSpeedTrees, OperationWhen::After, 0, "", "");
            }
            "forcedraw" => {
                self.select_class("").force_draw = true;
                self.last.clear();
            }
            "select" => {
                let Some(&name) = rest.first() else {
                    self.failed = true;
                    return;
                };
                self.select_class(name);
                self.last.clear();
            }
            "sort" => self.sort(rest),
            "depth" => {}
            "keep" => self.keep(rest),
            "render" => self.render(rest),
            _ => self.continue_last(words),
        }
    }

    fn continue_last(&mut self, words: &[&str]) {
        if self.last.is_empty() {
            self.failed = true;
            return;
        }
        match self.last.as_str() {
            "include" => self.include(words),
            "exclude" => self.exclude(words),
            "effect" => self.effect(words),
            "requires" => self.requires(words),
            _ => {}
        }
    }

    fn kind_of(word: &str) -> Option<DirectiveKind> {
        match word.to_ascii_lowercase().as_str() {
            "class" => Some(DirectiveKind::Class),
            "material" => Some(DirectiveKind::MaterialName),
            "semantic" => Some(DirectiveKind::SemanticName),
            "attribute" => Some(DirectiveKind::Attribute),
            "shadowcaster" => Some(DirectiveKind::ShadowCaster),
            "invisibleshadowcaster" => Some(DirectiveKind::InvisibleShadowCaster),
            "supportsmultipass" => Some(DirectiveKind::MultiPass),
            _ => None,
        }
    }

    fn value(&mut self, kind: DirectiveKind, word: &str) -> Option<Directive> {
        let mut directive = Directive {
            kind,
            ..Directive::default()
        };
        match kind {
            DirectiveKind::Class => {
                let Some(mask) = category_mask(word) else {
                    self.failed = true;
                    return None;
                };
                directive.categories = mask;
            }
            DirectiveKind::Attribute => {
                let Some(bit) = attribute_bit(word) else {
                    self.failed = true;
                    return None;
                };
                directive.bits = bit;
            }
            DirectiveKind::ShadowCaster | DirectiveKind::InvisibleShadowCaster => {
                directive.bits = partition_mask(to_int(word));
            }
            DirectiveKind::MultiPass => {
                directive.flag = word.eq_ignore_ascii_case("true");
            }
            _ => {
                directive.name = word.to_owned();
            }
        }
        Some(directive)
    }

    fn include(&mut self, words: &[&str]) {
        #[derive(PartialEq, Eq)]
        enum State {
            Kind,
            Wanted,
            Made,
            ClassName,
            Done,
        }

        self.last = "include".to_owned();
        let mut state = State::Kind;
        let mut directive = None;
        let mut kind = None;
        let mut class_name = String::new();

        for &word in words {
            match state {
                State::Done => break,
                State::Kind => {
                    if word.eq_ignore_ascii_case("all") {
                        directive = Some(Directive::default());
                        state = State::Made;
                        continue;
                    }
                    let Some(k) = Self::kind_of(word) else {
                        return;
                    };
                    kind = Some(k);
                    state = State::Wanted;
                }
                State::Wanted => {
                    let Some(d) = self.value(kind.expect("set in Kind"), word) else {
                        return;
                    };
                    directive = Some(d);
                    state = State::Made;
                }
                State::Made => {
                    if !word.eq_ignore_ascii_case("in") {
                        self.failed = true;
                        return;
                    }
                    state = State::ClassName;
                }
                State::ClassName => {
                    class_name = word.to_owned();
                    state = State::Done;
                }
            }
        }

        let Some(directive) = directive else {
            self.failed = true;
            return;
        };
        if state != State::Made && state != State::Done {
            self.failed = true;
            return;
        }
        add_directive(&mut self.select_class(&class_name).includes, directive);
    }

    fn exclude(&mut self, words: &[&str]) {
        self.last = "exclude".to_owned();
        let mut directive = None;
        let mut kind = None;

        for &word in words {
            if directive.is_some() {
                break;
            }
            if let Some(k) = kind {
                let Some(d) = self.value(k, word) else {
                    return;
                };
                directive = Some(d);
            } else if word.eq_ignore_ascii_case("all") {
                directive = Some(Directive::default());
            } else {
                let Some(k) = Self::kind_of(word) else {
                    return;
                };
                kind = Some(k);
            }
        }

        let Some(directive) = directive else {
            self.failed = true;
            return;
        };
        add_directive(&mut self.current_group().exclusions, directive);
    }

    fn add_op(&mut self, op_type: OperationType, when: OperationWhen, number: i32, first: &str, second: &str) {
        self.select_class("").operations.push(Operation {
            op_type,
            when,
            number,
            first: first.to_owned(),
            second: second.to_owned(),
        });
    }

    fn force(&mut self, words: &[&str]) {
        self.last.clear();
        if words.len() < 2 {
            return;
        }
        if words[0].eq_ignore_ascii_case("semantic") {
            self.add_op(
                OperationType::SemanticOverride,
                OperationWhen::PerObject,
                0,
                words[1],
                "",
            );
        } else if words[0].eq_ignore_ascii_case("material")
            && let Some((lib, obj)) = words[1].split_once('.')
        {
            self.add_op(OperationType::MaterialOverride, OperationWhen::PerObject, 0, lib, obj);
        }
    }

    fn trigger(&mut self, words: &[&str]) {
        self.last = "trigger".to_owned();
        let event = words.first().map_or(-1, |w| trigger_event(w));
        if event < 0 {
            self.failed = true;
            return;
        }
        let when = if matches!(event, 3 | 6 | 8) {
            OperationWhen::After
        } else {
            OperationWhen::Before
        };
        self.add_op(OperationType::EventTrigger, when, event, "", "");
    }

    fn effect(&mut self, words: &[&str]) {
        self.last = "effect".to_owned();
        let Some((eff, stage)) = words.first().and_then(|w| w.split_once('.')) else {
            self.failed = true;
            return;
        };
        self.add_op(OperationType::EffectStage, OperationWhen::Before, 0, eff, stage);
    }

    fn requires(&mut self, words: &[&str]) {
        self.last = "requires".to_owned();
        let gate =
            if words.len() >= 2 && words[0].eq_ignore_ascii_case("shadows") && words[1].eq_ignore_ascii_case("enabled")
            {
                Gate::ShadowsEnabled
            } else if words.first().is_some_and(|w| w.eq_ignore_ascii_case("fbeffects")) {
                Gate::FbEffects
            } else {
                Gate::None
            };
        if gate == Gate::None {
            self.failed = true;
            return;
        }
        self.select_class("").gate = gate;
    }

    fn shadows(&mut self, words: &[&str]) {
        let Some(&cmd) = words.first() else {
            self.failed = true;
            return;
        };
        let number = words.get(1).map(|w| to_int(w));
        if cmd.eq_ignore_ascii_case("partitiongroup") {
            let Some(n) = number else {
                self.failed = true;
                return;
            };
            self.add_op(OperationType::StartPartition, OperationWhen::Before, n, "", "");
            self.add_op(OperationType::StopPartition, OperationWhen::After, n, "", "");
        } else if cmd.eq_ignore_ascii_case("blurpartition") {
            self.add_op(
                OperationType::BlurPartition,
                OperationWhen::Before,
                number.unwrap_or(0),
                "",
                "",
            );
        } else if cmd.eq_ignore_ascii_case("bindbackbuffer") {
            self.add_op(OperationType::BindBackbuffer, OperationWhen::After, 0, "", "");
        } else if cmd.eq_ignore_ascii_case("resetinvisiblecasters") {
            self.add_op(
                OperationType::ResetInvisibleCasters,
                OperationWhen::PerObject,
                0,
                "",
                "",
            );
        } else {
            self.failed = true;
        }
    }

    fn sort(&mut self, words: &[&str]) {
        if words.len() < 2 || !words[0].eq_ignore_ascii_case("by") {
            return;
        }
        if words[1].eq_ignore_ascii_case("material") {
            self.add_op(OperationType::MaterialSort, OperationWhen::Before, 0, "", "");
        } else if words[1].eq_ignore_ascii_case("distance") && words.len() > 2 {
            let op = if words[2].eq_ignore_ascii_case("farthest") {
                OperationType::DistanceSortFarthest
            } else {
                OperationType::DistanceSortNearest
            };
            self.add_op(op, OperationWhen::Before, 0, "", "");
        }
    }

    fn keep(&mut self, words: &[&str]) {
        let Some(&arg) = words.first() else {
            return;
        };
        let target = self.select_class("");
        if arg.eq_ignore_ascii_case("copy") {
            target.keep_copy = true;
        } else if arg.eq_ignore_ascii_case("original") {
            target.keep_copy = false;
        }
    }

    fn render(&mut self, words: &[&str]) {
        let mut at = 0;
        if words.get(at).is_some_and(|w| w.eq_ignore_ascii_case("with")) {
            at += 1;
        }
        let Some(&mode) = words.get(at) else {
            self.failed = true;
            return;
        };
        at += 1;
        let target = self.select_class("");
        if mode.eq_ignore_ascii_case("disabled") {
            target.mode = RenderMode::Disabled;
        } else if mode.eq_ignore_ascii_case("batched") {
            target.mode = RenderMode::Batched;
        } else if mode.eq_ignore_ascii_case("multipass") {
            target.mode = RenderMode::Multipass;
        } else if mode.eq_ignore_ascii_case("pass") {
            target.mode = RenderMode::Pass;
            let Some(&pass_str) = words.get(at) else {
                self.failed = true;
                return;
            };
            target.pass = to_int(pass_str);
        } else {
            target.mode = RenderMode::Plain;
        }
    }
}

fn is_group(element: &str) -> bool {
    element.eq_ignore_ascii_case("SubmissionGroup") || element.eq_ignore_ascii_case("SubmissionClass")
}

fn past_markup(rest: &str) -> Option<usize> {
    if let Some(after) = rest.strip_prefix("<!--") {
        after.find("-->").map(|end| 4 + end + 3)
    } else if let Some(after) = rest.strip_prefix("<?") {
        after.find("?>").map(|end| 2 + end + 2)
    } else {
        rest[2..].find('>').map(|end| 2 + end + 1)
    }
}

fn give_end_tag(tag: &str, open: &mut Vec<String>, builder: &mut Builder) -> bool {
    let element = tags::element_of(tag);
    if open.last().is_none_or(|top| top != element) {
        return false;
    }
    if is_group(element) {
        builder.close_group();
    }
    open.pop();
    true
}

fn give_start_tag(tag: &str, open: &mut Vec<String>, root: &mut bool, builder: &mut Builder) -> bool {
    let closes = tag.ends_with('/');
    let element = tags::element_of(tag);
    if element.is_empty() || (open.is_empty() && *root) {
        return false;
    }
    let directly_inside = open.len() == 1 && open[0].eq_ignore_ascii_case("SubmissionInstruction");
    *root = true;
    if element.eq_ignore_ascii_case("SubmissionInstruction") {
        builder.open_instruction(tag);
    } else if is_group(element) {
        builder.open_group(tag, directly_inside);
    }
    if builder.failed {
        return false;
    }
    if !closes {
        open.push(element.to_owned());
    } else if is_group(element) {
        builder.close_group();
    }
    true
}

fn walk(text: &str, builder: &mut Builder) -> bool {
    let mut open = Vec::new();
    let mut root = false;
    let mut at = 0;
    loop {
        let Some(rel_lt) = text[at..].find('<') else {
            builder.text(&text[at..]);
            break;
        };
        let lt = at + rel_lt;
        builder.text(&text[at..lt]);
        let rest = &text[lt..];
        if rest.starts_with("<?") || rest.starts_with("<!") {
            let Some(past) = past_markup(rest) else {
                return false;
            };
            at = lt + past;
            continue;
        }
        let Some(gt) = rest.find('>') else {
            return false;
        };
        let mut tag = &rest[1..gt];
        at = lt + gt + 1;
        while let Some(&last) = tag.as_bytes().last()
            && tags::space(last)
        {
            tag = &tag[..tag.len() - 1];
        }
        let taken = if let Some(end_tag) = tag.strip_prefix('/') {
            give_end_tag(end_tag, &mut open, builder)
        } else {
            give_start_tag(tag, &mut open, &mut root, builder)
        };
        if !taken {
            return false;
        }
    }
    root && open.is_empty() && !builder.failed
}

/// Reads a submission program from its file's bytes; `None` where the engine would refuse the file.
pub fn read(bytes: &[u8]) -> Option<Program> {
    read_str(&String::from_utf8_lossy(bytes))
}

/// Reads a submission program from its file's text; `None` where the engine would refuse the file.
pub fn read_str(text: &str) -> Option<Program> {
    let mut builder = Builder::default();
    if !walk(text, &mut builder) {
        return None;
    }
    Some(builder.program)
}

/// The program the engine draws with when the file is missing or bad (`0x0046CE65` to `0x0046CE89`): one group of one
/// class that includes everything and draws by the plain mode.
pub fn fallback() -> Program {
    Program {
        id: String::new(),
        groups: vec![Group {
            id: String::new(),
            classes: vec![Class {
                includes: vec![Directive::default()],
                ..Class::default()
            }],
            exclusions: Vec::new(),
        }],
    }
}

/// Reads the program a camera would load from the file's bytes, or returns [`fallback`] where missing or invalid.
pub fn read_or_fallback(bytes: Option<&[u8]>) -> Loaded {
    if let Some(data) = bytes
        && let Some(program) = read(data)
    {
        return Loaded {
            program,
            fell_back: false,
        };
    }
    Loaded {
        program: fallback(),
        fell_back: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<SubmissionInstruction id="dadefaultsub">
    <SubmissionGroup id="shadows">
        requires shadows enabled
        shadows partitiongroup 0
        include shadowcaster 0 in part0, class opaque in part0
        select part0
        keep copy
        render with pass 1
        sort by material
    </SubmissionGroup>
    <SubmissionGroup id="opaque">
        exclude attribute hidden, class transparent
        include class opaque, class character # comment ignored
        trigger beginframe
        trigger endframe
        sort by distance farthest
        force semantic DepthOnly
    </SubmissionGroup>
    <SubmissionGroup id="rest">
        include all
        effect da_bloom.brightpass
        requires fbeffects
        speedtree renderAllFadedTrees
    </SubmissionGroup>
</SubmissionInstruction>"#;

    #[test]
    fn reads_program_and_classifies_nodes() {
        let program = read(SAMPLE.as_bytes()).unwrap();
        assert_eq!(program.id, "dadefaultsub");
        assert_eq!(program.groups.len(), 3);

        // Shadows group: unnamed class created by `requires` + `shadows`, then `part0`.
        let shadows = &program.groups[0];
        assert_eq!(shadows.id, "shadows");
        assert_eq!(shadows.classes.len(), 2);
        assert_eq!(shadows.classes[0].gate, Gate::ShadowsEnabled);
        assert_eq!(shadows.classes[0].operations_at(OperationWhen::Before).len(), 1);
        assert_eq!(shadows.classes[0].operations_at(OperationWhen::After).len(), 1);
        assert_eq!(shadows.classes[1].name, "part0");
        assert!(shadows.classes[1].keep_copy);
        assert_eq!(shadows.classes[1].mode, RenderMode::Pass);
        assert_eq!(shadows.classes[1].pass, 1);

        // Opaque group: two `include class` lines merged into one Class directive.
        let opaque = &program.groups[1];
        assert_eq!(opaque.exclusions.len(), 2);
        assert_eq!(opaque.classes[0].includes.len(), 1);
        assert_eq!(
            opaque.classes[0].includes[0].categories,
            category_mask("opaque").unwrap() | category_mask("character").unwrap()
        );
        assert_eq!(opaque.classes[0].operations_at(OperationWhen::Before).len(), 2);
        assert_eq!(opaque.classes[0].operations_at(OperationWhen::After).len(), 1);
        assert_eq!(opaque.classes[0].operations_at(OperationWhen::PerObject).len(), 1);

        // Node in shadow partition 0 and opaque: kept as copy in shadows/part0, then claimed by opaque/0.
        let node = Node {
            categories: category_mask("opaque").unwrap(),
            partitions: 1,
            ..Node::default()
        };
        assert_eq!(
            program.classify(&node),
            vec![Placement { group: 0, cls: 1 }, Placement { group: 1, cls: 0 }]
        );

        // Hidden node is excluded from opaque, so it falls through to rest.
        let hidden = Node {
            categories: category_mask("opaque").unwrap(),
            attributes: attribute::HIDDEN,
            ..Node::default()
        };
        assert_eq!(
            program.classify(&hidden),
            vec![Placement { group: 0, cls: 1 }, Placement { group: 2, cls: 0 }]
        );

        // Node with no material is accepted by no class.
        let no_mat = Node {
            has_material: false,
            ..Node::default()
        };
        assert!(program.classify(&no_mat).is_empty());
    }

    #[test]
    fn refuses_malformed_programs_and_falls_back() {
        // Line longer than 255 characters.
        let long_line = format!(
            "<SubmissionInstruction><SubmissionGroup>{}</SubmissionGroup></SubmissionInstruction>",
            "a".repeat(256)
        );
        assert_eq!(read_str(&long_line), None);

        // Unknown category name.
        assert_eq!(
            read_str(
                "<SubmissionInstruction><SubmissionGroup>include class bogus</SubmissionGroup></SubmissionInstruction>"
            ),
            None
        );

        // Mismatched tags.
        assert_eq!(
            read_str("<SubmissionInstruction><SubmissionGroup></Wrong></SubmissionInstruction>"),
            None
        );

        // Fallback on None or bad text.
        let loaded = read_or_fallback(None);
        assert!(loaded.fell_back);
        assert_eq!(loaded.program.groups.len(), 1);
        assert_eq!(
            loaded.program.classify(&Node::default()),
            vec![Placement { group: 0, cls: 0 }]
        );
    }

    #[test]
    fn trigger_events_and_categories_match_engine_tables() {
        assert_eq!(trigger_event("start"), 0);
        assert_eq!(trigger_event("STATICGEOM_START"), 5);
        assert_eq!(trigger_event("staticgeomend"), 6);
        assert_eq!(trigger_event("userdefined"), 10);
        assert_eq!(trigger_event("unknown"), -1);

        assert_eq!(category_mask("transparent"), Some(1));
        assert_eq!(category_mask("LOWLOD"), Some(1u64 << 37));
        assert_eq!(category_mask("missing"), None);
        assert_eq!(attribute_bit("invisiblecaster"), Some(attribute::INVISIBLE_CASTER));
        assert_eq!(attribute_bit("missing"), None);
    }
}
