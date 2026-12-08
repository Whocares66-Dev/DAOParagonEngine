use super::{AnimGroup, Header};

/// A bone's transform: the reference pose, and a pose a node gives it.
#[derive(Clone, Debug, PartialEq)]
pub struct Bone {
    pub name: String,
    pub position: [f32; 3],
    /// `w, x, y, z`.
    pub rotation: [f32; 4],
    /// A pose's is a delta.
    pub scale: [f32; 3],
}

impl Default for Bone {
    fn default() -> Self {
        Self {
            name: String::new(),
            position: [0.0; 3],
            rotation: [1.0, 0.0, 0.0, 0.0],
            scale: [1.0; 3],
        }
    }
}

/// A pose a node gives a bone: scaled by the node's value, added to the reference.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BonePose {
    pub node_index: u32,
    pub pose: Bone,
}

/// A bone the face moves, with the poses the nodes give it.
#[derive(Clone, Debug, PartialEq)]
pub struct MasterBone {
    pub reference: Bone,
    /// The reference rotation's conjugate, `w, x, y, z`.
    pub conjugate: [f32; 4],
    pub unknown_index: u32,
    pub unknown_float: f32,
    pub poses: Vec<BonePose>,
}

impl Default for MasterBone {
    fn default() -> Self {
        Self {
            reference: Bone::default(),
            conjugate: [1.0, 0.0, 0.0, 0.0],
            unknown_index: 0,
            unknown_float: 1.0,
            poses: Vec::new(),
        }
    }
}

/// A link into a node from another, by a link function (1 linear, 2 quadratic, 3 cubic, 4 sqrt, 5 negate, 6 inverse, 7
/// one-clamp, 8 constant, 9 corrective, 10 clamped linear, 0 null).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FaceGraphLink {
    pub input_node: u32,
    pub function_id: u32,
    pub parameters: Vec<f32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FaceGraphUserProperty {
    pub name: String,
    pub a: u32,
    pub b: u32,
    pub c: f32,
    pub strings: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FaceGraphNode {
    /// 0 combiner, 4 bone target, 8 material target.
    pub kind: u32,
    pub name: String,
    pub min: f32,
    pub min_reciprocal: f32,
    pub max: f32,
    pub max_reciprocal: f32,
    /// 0 sum, 1 multiply.
    pub input_operation: u32,
    pub links: Vec<FaceGraphLink>,
    pub user_properties: Vec<FaceGraphUserProperty>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PhonemeMapEntry {
    pub phoneme: u32,
    pub node: String,
    pub weight: f32,
}

/// What an `.fxa` holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Actor {
    pub header: Header,
    pub name: String,
    pub second_slot: u32,
    pub bones: Vec<MasterBone>,
    pub nodes: Vec<FaceGraphNode>,
    /// As the file's map holds it.
    pub node_index_by_name: Vec<(String, u32)>,
    pub default_group: AnimGroup,
    pub groups: Vec<AnimGroup>,
    pub phoneme_map: Vec<PhonemeMapEntry>,
    pub phoneme_names: Vec<String>,
}

impl Actor {
    /// Returns a node's index by its name from the file's map, or `None`.
    pub fn node_index(&self, node_name: &str) -> Option<u32> {
        self.node_index_by_name
            .iter()
            .find(|(name, _)| name == node_name)
            .map(|(_, idx)| *idx)
    }
}
