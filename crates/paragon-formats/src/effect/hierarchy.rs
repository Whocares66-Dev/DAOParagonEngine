use super::emitter::{Emitter, emitter_of};
use super::fields::*;
use super::parameter::Parameter;
use crate::bytes::ReadError;
use crate::gff4;
use crate::model;

/// A [`Part`]'s structs deeper than this are left out: the game's go three deep under a node.
const PARTS_DEEP: usize = 8;
/// Total unparsed [`Part`] structs read across an effect model, bounding non-cyclic DAG fan-out.
const MAX_PARTS: usize = 65_536;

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
    /// The blueprint's remote-material exports ([`model::Hierarchy::exports`]): the `xprt`s of the tint colour, the
    /// fresnel falloff and the alpha, from the top struct and from under any node, in the file's order.
    pub exports: Vec<model::Export>,
    pub total_exports: u32,
}

impl Effect {
    /// Returns the item of a name, in any case; `None` for none.
    pub fn find(&self, node: &str) -> Option<&Item> {
        self.items.iter().find(|item| item.node.is_named(node))
    }

    /// Returns what a clip's channel drives: the export of its name, in any case. `None` for a channel no item exports.
    pub fn drives(&self, channel: &str) -> Option<Driven<'_>> {
        for (i, item) in self.items.iter().enumerate() {
            for exported in &item.node.exports {
                if exported.is_named(channel) {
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

    /// Returns the remote-material export a clip's channel names, in any case; `None` for a channel that names none.
    pub fn remote_material_export(&self, channel: &str) -> Option<(&model::Export, Parameter)> {
        self.exports
            .iter()
            .find(|exported| exported.is_named(channel))
            .map(|exported| (exported, Parameter::of(exported.variable_type)))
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
        exports: hierarchy.exports,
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
    let mut ancestors = vec![root.offset()];
    let mut part_budget = MAX_PARTS;
    for top in root.structs_iter(CHILDREN).filter(is_node) {
        if nodes.len() == 0 {
            break;
        }
        collect_items(&top, 0, &mut ancestors, &mut part_budget, &mut nodes, &mut effect.items);
    }
    Ok(effect)
}

fn part_of(from: &gff4::Struct<'_>, deep: usize, ancestors: &mut Vec<usize>, budget: &mut usize) -> Option<Part> {
    let at = from.offset();
    if *budget == 0 || ancestors.contains(&at) {
        return None;
    }
    *budget -= 1;
    let mut parts = Vec::new();
    if deep < PARTS_DEEP {
        ancestors.push(at);
        for child in from.structs_iter(CHILDREN) {
            if *budget == 0 {
                break;
            }
            if let Some(part) = part_of(&child, deep + 1, ancestors, budget) {
                parts.push(part);
            }
        }
        ancestors.pop();
    }
    Some(Part {
        label: from.label().to_owned(),
        fields: fields_of(from),
        parts,
    })
}

fn is_node(from: &gff4::Struct<'_>) -> bool {
    from.has(CHILDREN) && from.has(MMH_NAME)
}

/// Walks structs in the same pre-order as `model::read` so each matches the next decoded node.
fn collect_items(
    from: &gff4::Struct<'_>,
    deep: usize,
    ancestors: &mut Vec<usize>,
    part_budget: &mut usize,
    nodes: &mut std::vec::IntoIter<model::Node>,
    items: &mut Vec<Item>,
) {
    let at = from.offset();
    if deep > model::NODES_DEEP || ancestors.contains(&at) {
        return;
    }
    let Some(node) = nodes.next() else { return };
    ancestors.push(at);
    items.push(item_of(node, from, ancestors, part_budget));
    for child in from.structs_iter(CHILDREN).filter(is_node) {
        if nodes.len() == 0 {
            break;
        }
        collect_items(&child, deep + 1, ancestors, part_budget, nodes, items);
    }
    ancestors.pop();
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

fn item_of(node: model::Node, from: &gff4::Struct<'_>, ancestors: &mut Vec<usize>, part_budget: &mut usize) -> Item {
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
        if !is_read(item.node.kind, child.label())
            && let Some(part) = part_of(&child, 0, ancestors, part_budget)
        {
            item.parts.push(part);
        }
    }
    item
}

#[cfg(test)]
mod hierarchy_tests {
    use super::*;
    use crate::gff4::GENERIC;
    use crate::gff4::test_file::{GENERIC_REFS, Gff4, STRING, U32};

    #[test]
    fn drives_splat_exports_and_exposes_remote_material_exports() {
        let mut g = Gff4::new(*b"MMH ", *b"V0.1");
        let root_t = g.template(*b"mdlh", &[(6005, STRING, 0), (CHILDREN, GENERIC, GENERIC_REFS)]);
        let nemt_t = g.template(*b"nemt", &[(MMH_NAME, STRING, 0), (CHILDREN, GENERIC, GENERIC_REFS)]);
        let spla_t = g.template(*b"spla", &[(CHILDREN, GENERIC, GENERIC_REFS)]);
        let xprt_t = g.template(*b"xprt", &[(6052, STRING, 0), (6238, U32, 0)]);

        let root = g.add(root_t);
        let root_xprt = g.add(xprt_t);
        g.string(root_xprt, 6052, "fx_rm_alpha");
        g.u32(root_xprt, 6238, 35);

        let splat_xprt = g.add(xprt_t);
        g.string(splat_xprt, 6052, "pool_SplatColourMultiplier");
        g.u32(splat_xprt, 6238, 37);

        let node_xprt = g.add(xprt_t);
        g.string(node_xprt, 6052, "fx_rm_tint");
        g.u32(node_xprt, 6238, 33);

        let spla = g.add(spla_t);
        g.generic_structs(spla, CHILDREN, &[splat_xprt]);

        let emit = g.add(nemt_t);
        g.string(emit, MMH_NAME, "pool");
        g.generic_structs(emit, CHILDREN, &[spla, node_xprt]);

        g.generic_structs(root, CHILDREN, &[root_xprt, emit]);

        let effect = read(&g.bytes()).expect("effect");
        let driven = effect.drives("POOL_SPLATCOLOURMULTIPLIER").expect("splat export bound");
        assert_eq!(driven.item, 0);
        assert_eq!(driven.parameter, Parameter::SplatColourMultiplier);

        let (root_exp, param) = effect
            .remote_material_export("FX_RM_ALPHA")
            .expect("top-level export bound");
        assert_eq!(root_exp.name, "fx_rm_alpha");
        assert_eq!(param, Parameter::RemoteMaterialAlpha);

        // A remote material's export under a node is the blueprint's, not the node's.
        let (node_exp, param) = effect
            .remote_material_export("FX_RM_TINT")
            .expect("node-level export bound");
        assert_eq!(node_exp.name, "fx_rm_tint");
        assert_eq!(param, Parameter::RemoteMaterialTintColour);
        assert!(effect.drives("FX_RM_TINT").is_none());
        assert!(effect.find("POOL").is_some());
    }

    #[test]
    fn self_referencing_node_and_part_terminate_cleanly() {
        let mut g = Gff4::new(*b"MMH ", *b"V0.1");
        let root_t = g.template(*b"mdlh", &[(6005, STRING, 0), (CHILDREN, GENERIC, GENERIC_REFS)]);
        let node_t = g.template(*b"node", &[(MMH_NAME, STRING, 0), (CHILDREN, GENERIC, GENERIC_REFS)]);
        let part_t = g.template(*b"cust", &[(CHILDREN, GENERIC, GENERIC_REFS)]);

        let root = g.add(root_t);
        let looper = g.add(node_t);
        g.string(looper, MMH_NAME, "looper");
        let cyclic_part = g.add(part_t);
        g.generic_structs(cyclic_part, CHILDREN, &[cyclic_part, cyclic_part, looper]);
        g.generic_structs(looper, CHILDREN, &[looper, looper, cyclic_part]);
        let sibling = g.add(node_t);
        g.string(sibling, MMH_NAME, "sibling");
        g.generic_structs(sibling, CHILDREN, &[]);
        g.generic_structs(root, CHILDREN, &[looper, sibling]);

        let effect = read(&g.bytes()).expect("cyclic effect terminates cleanly");
        assert_eq!(effect.items.len(), 2);
        assert_eq!(effect.items[0].node.name, "looper");
        assert_eq!(effect.items[0].parts.len(), 1);
        assert_eq!(effect.items[0].parts[0].label, "cust");
        assert!(effect.items[0].parts[0].parts.is_empty());
        assert_eq!(effect.items[1].node.name, "sibling");
    }
}
