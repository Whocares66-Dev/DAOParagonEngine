use paragon_formats::{mesh as fmt_mesh, model as fmt_model};

use crate::{Error, Result, profile};

/// A cloth's attachment (core's model::ClothAttachment), as `PhysicsCloth::AttachToShapes` (0x008304F0) reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClothAttachment {
    /// MMHClothAttachmentType: 1 in the banners.
    pub kind: u32,
    /// MMHClothAttachmentVertexID, None for the file's null.
    pub vertex: Option<u32>,
    /// MMHClothAttachmentFlagTwoWayAttachment: bit 0 of the flags handed to PhysX.
    pub two_way: bool,
    /// MMHClothAttachmentFlagTearableAttachment: bit 1 of those flags.
    pub tearable: bool,
    /// MMHClothAttachmentShapeName: the object's shape a type-2 or type-3 attachment names, "" for none.
    pub shape: String,
    /// MMHClothAttachmentLocalPos: where in that shape's frame a type-3 vertex is attached, where the file has one.
    pub local_position: Option<[f32; 3]>,
}

/// A cloth node's cloth (core's model::Cloth): the parts of PhysX 2.x's NxClothDesc the simulation uses, with the mesh
/// at rest in the node's frame.
#[derive(Clone, Debug)]
pub struct Cloth {
    /// MMHMaterialObject, the .mao with no extension.
    pub material: String,
    pub stretching_stiffness: f32,
    pub bending_stiffness: f32,
    pub damping: f32,
    pub density: f32,
    pub solver_iterations: u32,
    pub external_acceleration: [f32; 3],
    /// The flag fields as bits, see [`Cloth::GRAVITY`] and the others.
    pub flags: u32,
    pub positions: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    pub attachments: Vec<ClothAttachment>,
}

impl Cloth {
    pub const GRAVITY: u32 = 1 << 5;
    pub const BENDING: u32 = 1 << 6;
    pub const DAMPING: u32 = 1 << 8;
}

pub use fmt_model::NodeKind;

/// A node of a model's tree.
#[derive(Clone, Debug)]
pub struct Node {
    pub name: String,
    pub kind: NodeKind,
    pub parent: Option<usize>,
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: f32,
    pub bone: Option<u32>,
    /// A `crst` node's MMHNodeCrustHookID: the place on a creature it is an effect's hook for.
    pub crust_hook: Option<u8>,
    pub mesh: Option<MeshRef>,
    /// A weapon trail node's (wtrl) streak.
    pub trail: Option<WeaponTrail>,
}

/// A weapon trail node's material and how long a streak it draws (core's model::WeaponTrail).
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponTrail {
    /// MMHMaterialObject, the .mao with no extension.
    pub material: String,
    /// MMHWeapontrailSegmentLength: the edge's length along the node's z, in metres.
    pub segment_length: f32,
    /// MMHWeapontrailDuration, in seconds.
    pub duration: f32,
    /// MMHUseVariationTint.
    pub use_variation_tint: bool,
}

/// A mesh node's chunk, material and bones.
#[derive(Clone, Debug)]
pub struct MeshRef {
    pub chunk: String,
    pub material: String,
    pub part: String,
    pub bones_used: Vec<i32>,
    /// MMHMeshCutAway: a mesh the area's cutoff fades and hides (a roof, an upper floor).
    pub cut_away: bool,
    /// MMHUseVariationTint: a visual effect's tint reaches this mesh's material (`Object::SetTint`, 0x00546700).
    pub use_variation_tint: bool,
    /// MMHMeshCastRuntimeShadow (6176): the mesh casts into the sun's shadow maps (`ReadMeshBlueprint` 0x00594F5A into
    /// the blueprint's +0x1A4, the node's casts-shadow slot 0x0055B450; DAOLib #322).
    pub casts_shadow: bool,
    /// MMHMeshIsVFXMesh (6334): the mesh is a VFX mesh node (`ObjectNodeVFXMesh`).
    pub is_vfx_mesh: bool,
}

/// A model's hierarchy (`.mmh`): its nodes, their meshes, trails and cloths, and its bones.
pub struct Model(fmt_model::Hierarchy);

/// The material a node names, as the shim kept one per node: its mesh's, else its trail's, else its cloth's.
fn node_material(node: &fmt_model::Node) -> String {
    if let Some(mesh) = &node.mesh {
        mesh.material.clone()
    } else if let Some(trail) = &node.trail {
        trail.material.clone()
    } else if let Some(cloth) = &node.cloth {
        cloth.material.clone()
    } else {
        String::new()
    }
}

impl Model {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Model::parse");
        fmt_model::read(bytes)
            .map(Self)
            .map_err(|e| Error(format!("not a model hierarchy: {e}")))
    }

    pub fn name(&self) -> String {
        self.0.name.clone()
    }

    /// The .msh the model's chunks are in, as the file names it.
    pub fn mesh_file(&self) -> String {
        self.0.mesh_file.clone()
    }

    /// The model's authored axis-aligned bounding box (`[min, max]`, four floats each).
    pub fn bounding_box(&self) -> [[f32; 4]; 2] {
        self.0.bounding_box
    }

    /// Whether the hierarchy contains any emitter nodes (`nemt`).
    pub fn has_emitters(&self) -> bool {
        self.0.nodes.iter().any(|n| n.kind == NodeKind::Emitter)
    }

    /// Whether the hierarchy contains any point light nodes (`nplt`).
    pub fn has_lights(&self) -> bool {
        self.0.nodes.iter().any(|n| n.kind == NodeKind::Light)
    }

    /// Whether the hierarchy carries a remote material overlay (`MMHRemoteMaterialTint`).
    pub fn has_remote_material(&self) -> bool {
        self.0.has_remote_material
    }

    /// Whether the hierarchy contains any VFX mesh nodes (`MMHMeshIsVFXMesh`).
    pub fn has_vfx_meshes(&self) -> bool {
        self.0
            .nodes
            .iter()
            .any(|n| n.mesh.as_ref().is_some_and(|m| m.is_vfx_mesh))
    }

    /// Whether the hierarchy contains any VFX/light parts (`nemt` emitters, `nplt` lights, VFX meshes,
    /// or a remote material overlay) that are instantiated by the VFX runtime.
    pub fn has_vfx_parts(&self) -> bool {
        self.has_emitters() || self.has_lights() || self.has_remote_material() || self.has_vfx_meshes()
    }

    /// The nodes in the file's order, each before its children.
    pub fn nodes(&self) -> Vec<Node> {
        self.0
            .nodes
            .iter()
            .map(|n| {
                let mesh = n.mesh.as_ref().map(|m| MeshRef {
                    chunk: m.chunk.clone(),
                    material: m.material.clone(),
                    part: m.part.clone(),
                    bones_used: m.bones_used.clone(),
                    cut_away: m.cut_away,
                    use_variation_tint: m.use_variation_tint,
                    casts_shadow: m.casts_runtime_shadow,
                    is_vfx_mesh: m.is_vfx_mesh,
                });
                let trail = n.trail.as_ref().map(|t| WeaponTrail {
                    material: node_material(n),
                    segment_length: t.segment_length,
                    duration: t.duration,
                    use_variation_tint: t.use_variation_tint,
                });
                Node {
                    name: n.name.clone(),
                    kind: n.kind,
                    parent: n.parent,
                    translation: n.translation,
                    rotation: n.rotation,
                    scale: n.scale.unwrap_or(1.0),
                    bone: n.bone,
                    crust_hook: n.crust_hook,
                    mesh,
                    trail,
                }
            })
            .collect()
    }

    /// A cloth node's (nclt) cloth: its NxClothDesc, its attachments and its mesh at rest, in the node's frame. None
    /// for a node that is no cloth or whose mesh is not whole.
    pub fn cloth(&self, node: usize) -> Option<Cloth> {
        let n = self.0.nodes.get(node)?;
        let cloth = n.cloth.as_ref()?;
        let rest = cloth.rest.as_ref()?;
        let place = rest.find(fmt_mesh::Usage::Position, 0)?;
        let places = rest.floats(place)?;
        let coords = rest
            .find(fmt_mesh::Usage::TexCoord, 0)
            .and_then(|coord| rest.floats(coord))
            .unwrap_or_default();
        let indices = rest.indices();
        if places.len() != rest.vertex_count as usize || indices.len() != rest.index_count as usize {
            return None;
        }
        let positions = places.iter().map(|p| [p[0], p[1], p[2]]).collect();
        let uvs = (0..places.len())
            .map(|i| coords.get(i).map_or([0.0, 0.0], |t| [t[0], t[1]]))
            .collect();
        let attachments = cloth
            .attachments
            .iter()
            .map(|a| ClothAttachment {
                kind: a.kind,
                vertex: (a.vertex != u32::MAX).then_some(a.vertex),
                two_way: a.two_way,
                tearable: a.tearable,
                shape: a.shape.clone(),
                local_position: a.local_position,
            })
            .collect();
        Some(Cloth {
            material: node_material(n),
            stretching_stiffness: cloth.stretching_stiffness,
            bending_stiffness: cloth.bending_stiffness,
            damping: cloth.damping_coefficient,
            density: cloth.density,
            solver_iterations: cloth.solver_iterations,
            external_acceleration: cloth.external_acceleration,
            flags: cloth.flags,
            positions,
            uvs,
            indices,
            attachments,
        })
    }

    /// Each bone's node, None for a bone no node carries.
    pub fn bones(&self) -> Vec<Option<usize>> {
        self.0.bones().collect()
    }
}
