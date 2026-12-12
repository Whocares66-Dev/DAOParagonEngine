use super::emitter::{Emitter, emitter_of};
use super::fields::*;
use super::parameter::Parameter;
use crate::bytes::ReadError;
use crate::gff4;
use crate::model;

/// A [`Part`]'s structs deeper than this are left out: the game's go three deep under a node.
const PARTS_DEEP: usize = 8;

/// A struct of a node that the typed members do not read: its label and fields.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    pub label: String,
    pub fields: Vec<Raw>,
    pub parts: Vec<Self>,
}

/// A point light: an `nplt` node's fields.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Light {
    pub colour: [f32; 4],
    pub radius: f32,
    pub is_static: bool,
    pub intensity_variation: f32,
    pub intensity_period: f32,
    pub intensity_period_delta: f32,
    pub affect_domain: u8,
    pub can_be_occluded: bool,
    pub use_variation_tint: bool,
    pub version: u8,
}

/// One node of the effect's model, and what its kind makes it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub node: model::Node,
    pub emitter: Option<Emitter>,
    pub light: Option<Light>,
    /// A `nemg`'s or a `mshh`'s `MMHMaterialObject`.
    pub material: String,
    /// Its `bbox`: the least and most corners.
    pub bounds: Option<[[f32; 4]; 2]>,
    /// Every field of its struct that is no list nor struct, as the file has it.
    pub fields: Vec<Raw>,
    /// Its structs no typed member reads.
    pub parts: Vec<Part>,
}

/// What a clip's channel drives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Driven<'a> {
    /// Index in [`Effect::items`].
    pub item: usize,
    pub exported: &'a model::Export,
    pub parameter: Parameter,
}

/// The remote material an effect puts on what it is a crust of: the model's own fields. The exe reads it only when the
/// model has the tint, each other field with the default given here.
#[derive(Clone, Debug, PartialEq)]
pub struct RemoteMaterial {
    pub decal: String,
    pub fresnel_falloff: f32,
    pub invert_fresnel: bool,
    pub alpha: f32,
    pub tint: [f32; 4],
}

impl Default for RemoteMaterial {
    fn default() -> Self {
        Self {
            decal: String::new(),
            fresnel_falloff: 1.0,
            invert_fresnel: false,
            alpha: 0.0,
            tint: [1.0; 4],
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Effect {
    pub name: String,
    /// `MMHEmitterPresimulateTime`, seconds.
    pub presimulate_time: f32,
    pub remote_material: Option<RemoteMaterial>,
    /// The model's nodes, in [`model::read`]'s order.
    pub items: Vec<Item>,
    pub total_exports: u32,
}

impl Effect {
    /// Returns the item of a name, in any case; `None` for none.
    pub fn find(&self, node: &str) -> Option<&Item> {
        self.items.iter().find(|item| same_name(&item.node.name, node))
    }

    /// Returns what a clip's channel drives: the export of its name, in any case. `None` for a channel no item exports.
    pub fn drives(&self, channel: &str) -> Option<Driven<'_>> {
        for (i, item) in self.items.iter().enumerate() {
            for exported in &item.node.exports {
                if same_name(&exported.name, channel) {
                    return Some(Driven {
                        item: i,
                        exported,
                        parameter: Parameter::of(exported.variable_type),
                    });
                }
            }
        }
        None
    }
}

/// Reads an effect's model (`.mmh`) as its parts. Refuses bytes that are no model hierarchy.
pub fn read(bytes: &[u8]) -> Result<Effect, ReadError> {
    let hierarchy = model::read(bytes)?;
    let file = gff4::File::parse(bytes)?;
    let root = file.root().ok_or(ReadError {
        at: 0,
        what: "an effect model: a top struct",
    })?;
    let mut effect = Effect {
        name: hierarchy.name,
        presimulate_time: f(&root, PRESIMULATE_TIME, 0.0),
        remote_material: None,
        items: Vec::with_capacity(hierarchy.nodes.len()),
        total_exports: u32_of(&root, TOTAL_EXPORTS),
    };
    if root.has(REMOTE_TINT) {
        let none = RemoteMaterial::default();
        effect.remote_material = Some(RemoteMaterial {
            decal: text(&root, REMOTE_DECAL),
            fresnel_falloff: f(&root, REMOTE_FRESNEL_FALLOFF, none.fresnel_falloff),
            invert_fresnel: flag(&root, REMOTE_INVERT_FRESNEL),
            alpha: f(&root, REMOTE_ALPHA, none.alpha),
            tint: floats_or(&root, REMOTE_TINT, none.tint),
        });
    }
    let mut nodes = hierarchy.nodes.into_iter();
    for top in root.structs_iter(CHILDREN).filter(is_node) {
        collect_items(&top, 0, &mut nodes, &mut effect.items);
    }
    Ok(effect)
}

fn same_name(a: &str, b: &str) -> bool {
    a.chars()
        .flat_map(char::to_lowercase)
        .eq(b.chars().flat_map(char::to_lowercase))
}

fn part_of(from: &gff4::Struct<'_>, deep: usize) -> Part {
    let mut parts = Vec::new();
    if deep < PARTS_DEEP {
        for child in from.structs_iter(CHILDREN) {
            parts.push(part_of(&child, deep + 1));
        }
    }
    Part {
        label: from.label().to_owned(),
        fields: fields_of(from),
        parts,
    }
}

fn is_node(from: &gff4::Struct<'_>) -> bool {
    from.has(CHILDREN) && from.has(MMH_NAME)
}

/// Walks structs in the same pre-order as `model::read` so each matches the next decoded node.
fn collect_items(
    from: &gff4::Struct<'_>,
    deep: usize,
    nodes: &mut impl Iterator<Item = model::Node>,
    items: &mut Vec<Item>,
) {
    if deep > model::NODES_DEEP {
        return;
    }
    let Some(node) = nodes.next() else { return };
    items.push(item_of(node, from));
    for child in from.structs_iter(CHILDREN).filter(is_node) {
        collect_items(&child, deep + 1, nodes, items);
    }
}

fn light_of(node: &gff4::Struct<'_>) -> Light {
    Light {
        colour: floats_or(node, LIGHT_COLOUR, [0.0; 4]),
        radius: f(node, LIGHT_RADIUS, 0.0),
        is_static: flag(node, LIGHT_IS_STATIC),
        intensity_variation: f(node, INTENSITY_VARIATION, 0.0),
        intensity_period: f(node, INTENSITY_PERIOD, 0.0),
        intensity_period_delta: f(node, INTENSITY_PERIOD_DELTA, 0.0),
        affect_domain: u8_of(node, AFFECT_DOMAIN),
        can_be_occluded: flag(node, CAN_BE_OCCLUDED),
        use_variation_tint: flag(node, VARIATION_TINT),
        version: u8_of(node, LIGHT_VERSION),
    }
}

fn is_read(kind: model::NodeKind, child: &str) -> bool {
    if matches!(child, "trsl" | "rota" | "scal" | "xprt" | "bbox") {
        return true;
    }
    kind == model::NodeKind::Emitter && matches!(child, "amap" | "spnv" | "emas" | "spla")
}

fn item_of(node: model::Node, from: &gff4::Struct<'_>) -> Item {
    let kind = node.kind;
    let mut item = Item {
        emitter: (kind == model::NodeKind::Emitter).then(|| emitter_of(from)),
        light: (kind == model::NodeKind::Light).then(|| light_of(from)),
        material: if matches!(kind, model::NodeKind::EmitterGroup | model::NodeKind::Mesh) {
            text(from, MATERIAL_OBJECT)
        } else {
            String::new()
        },
        node,
        bounds: None,
        fields: fields_of(from),
        parts: Vec::new(),
    };
    for child in from.structs_iter(CHILDREN) {
        if is_node(&child) {
            continue;
        }
        if child.label() == "bbox" {
            item.bounds = Some([
                floats_or(&child, BOX_MIN, [0.0; 4]),
                floats_or(&child, BOX_MAX, [0.0; 4]),
            ]);
        }
        if !is_read(item.node.kind, child.label()) {
            item.parts.push(part_of(&child, 0));
        }
    }
    item
}
