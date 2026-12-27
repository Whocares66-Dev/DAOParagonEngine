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
    /// Exported transform animation track target (`xprt` `_translation`/`_rotation` prefix, lowercased)
    /// when a valid export slot (`controller_index != u32::MAX`) is present (`ModelAnimation::BindTracks`
    /// 0x008164C0). `None` when no transform export exists (callers fall back to `name`).
    pub anim_target: Option<String>,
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

/// Extracts the lowercased transform track target name from a node's `xprt` exports
/// (`ModelAnimation::BindTracks` 0x008164C0 / `BuildExportValues` 0x005665B0).
fn anim_target_of(exports: &[fmt_model::Export]) -> Option<String> {
    exports.iter().find_map(|export| {
        if export.controller_index == u32::MAX {
            return None;
        }
        let lower = export.name.to_ascii_lowercase();
        lower
            .strip_suffix("_translation")
            .or_else(|| lower.strip_suffix("_rotation"))
            .filter(|prefix| !prefix.is_empty())
            .map(str::to_owned)
    })
}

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

    /// The .msh the model's chunks are in, as the file names it (MMHModelHierarchyModelDataName, 6005). A model of
    /// several meshes may name none here: [`Model::mesh_files`] has them all.
    pub fn mesh_file(&self) -> String {
        self.0.mesh_file.clone()
    }

    /// Every .msh the model's chunks are in, in the order a mesh node's [`Model::mesh_index`] counts them: the file's
    /// own (6005) where it names one, then its MMHModelMeshNameList's (6306), as `ReadObjectBlueprint` (0x00595E90)
    /// gathers the names. Twelve of the install's models (the area and cone reticles `fxg_aoe_p` and `fxg_cone_p`
    /// among them) keep their chunks in the list's files alone.
    pub fn mesh_files(&self) -> &[String] {
        &self.0.mesh_files
    }

    /// Which of [`Model::mesh_files`] a mesh node's chunk is in: the one its MMHNodeMeshName (6307) names, in any
    /// case, and the first for a node that names none or one the model has not (`ReadMeshBlueprint` 0x00594D40 leaves
    /// the blueprint's index at its constructor's 0). None for a node with no mesh.
    pub fn mesh_index(&self, node: usize) -> Option<usize> {
        self.mesh_of(node).map(|mesh| mesh.mesh_index)
    }

    /// The .msh a mesh node's chunk is in, as the model names it: [`Model::mesh_files`] at the node's
    /// [`Model::mesh_index`], where `VisitMeshNode` (0x0058C850) looks the chunk up. None for a node with no mesh.
    pub fn mesh_file_for(&self, node: usize) -> Option<&str> {
        self.mesh_of(node).map(|mesh| self.0.mesh_file_for(mesh))
    }

    /// MMHMeshDefaultHidden (6346): the mesh node is made hidden, bit 0x400 of its node's flags
    /// (`ObjectNodeMeshBlueprint::Instantiate` 0x0057D010); off for a node with no mesh. No model of the install sets
    /// it.
    pub fn mesh_default_hidden(&self, node: usize) -> bool {
        self.mesh_of(node).is_some_and(|mesh| mesh.default_hidden)
    }

    /// A cloth node's MMHMeshCastRuntimeShadow (6176): the cloth casts into the shadow maps (`ReadClothBlueprint`
    /// 0x005918A0 keeps it on the node's blueprint as a mesh's is); off for a node that is no cloth.
    pub fn cloth_casts_runtime_shadow(&self, node: usize) -> bool {
        self.cloth_of(node).is_some_and(|cloth| cloth.casts_runtime_shadow)
    }

    /// A cloth node's collision groups mask, the bits its MMHShapeCollisionMask fields set as a physics shape's do
    /// (`ReadClothBlueprint` 0x005918A0: every bit for All, else each group's own with bit 31 beside any), 0 for a
    /// cloth that names none. None for a node that is no cloth.
    pub fn cloth_collision_mask(&self, node: usize) -> Option<u32> {
        self.cloth_of(node).map(|cloth| cloth.collision_mask)
    }

    fn mesh_of(&self, node: usize) -> Option<&fmt_model::MeshRef> {
        self.0.nodes.get(node)?.mesh.as_ref()
    }

    fn cloth_of(&self, node: usize) -> Option<&fmt_model::Cloth> {
        self.0.nodes.get(node)?.cloth.as_ref()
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
                    anim_target: anim_target_of(&n.exports),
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

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_formats::collision;
    use paragon_formats::gff4::{LIST, Type};
    use paragon_formats::gff4_writer::{FieldSpec, Writer};

    const MMH_NAME: u32 = 6000;
    const MODEL_MESH_FILE: u32 = 6005;
    const MESH_GROUP_NAME: u32 = 6006;
    const MASK_ITEMS: u32 = 6065;
    const MASK_STATIC_GEOMETRY: u32 = 6069;
    const MESH_CAST_RUNTIME_SHADOW: u32 = 6176;
    const MODEL_MESH_LIST: u32 = 6306;
    const NODE_MESH_NAME: u32 = 6307;
    const MESH_DEFAULT_HIDDEN: u32 = 6346;
    const CHILDREN: u32 = 6999;

    /// A model of two meshes as the install's twelve are (no mesh file of its own, two in its list): node 0 a mesh in
    /// the list's second file, named in another case and made hidden; node 1 a cloth under it, casting shadows and
    /// colliding with items and static geometry; node 2 a mesh that names no file.
    fn two_mesh_model() -> Model {
        let mut w = Writer::new("MMH ", "V0.1");
        let leaf = w.add_template("node", &[FieldSpec::scalar(MMH_NAME, Type::String)]);
        let cloth = w.add_template(
            "nclt",
            &[
                FieldSpec::scalar(MMH_NAME, Type::String),
                FieldSpec::scalar(MASK_ITEMS, Type::U8),
                FieldSpec::scalar(MASK_STATIC_GEOMETRY, Type::U8),
                FieldSpec::scalar(MESH_CAST_RUNTIME_SHADOW, Type::U8),
                FieldSpec::of_struct(CHILDREN, leaf, LIST),
            ],
        );
        let mesh = w.add_template(
            "mshh",
            &[
                FieldSpec::scalar(MMH_NAME, Type::String),
                FieldSpec::scalar(MESH_GROUP_NAME, Type::String),
                FieldSpec::scalar(NODE_MESH_NAME, Type::String),
                FieldSpec::scalar(MESH_DEFAULT_HIDDEN, Type::U8),
                FieldSpec::of_struct(CHILDREN, cloth, LIST),
            ],
        );
        let root = w.root(
            "mdlh",
            &[
                FieldSpec::scalar(MMH_NAME, Type::String),
                FieldSpec::scalar(MODEL_MESH_FILE, Type::String),
                FieldSpec::typed(MODEL_MESH_LIST, Type::String, LIST),
                FieldSpec::of_struct(CHILDREN, mesh, LIST),
            ],
        );
        w.string(root, MMH_NAME, "fxg_aoe_p");
        w.string(root, MODEL_MESH_FILE, "");
        w.strings(root, MODEL_MESH_LIST, &["first.msh", "Second.msh"]);
        let meshes = w.structs(root, CHILDREN, 2);
        w.string(meshes[0], MMH_NAME, "ring");
        w.string(meshes[0], MESH_GROUP_NAME, "ring_chunk");
        w.string(meshes[0], NODE_MESH_NAME, "SECOND.MSH");
        w.u8(meshes[0], MESH_DEFAULT_HIDDEN, 1);
        let banner = w.structs(meshes[0], CHILDREN, 1)[0];
        w.string(banner, MMH_NAME, "banner");
        w.u8(banner, MASK_ITEMS, 1);
        w.u8(banner, MASK_STATIC_GEOMETRY, 1);
        w.u8(banner, MESH_CAST_RUNTIME_SHADOW, 1);
        w.string(meshes[1], MMH_NAME, "disc");
        w.string(meshes[1], MESH_GROUP_NAME, "disc_chunk");
        w.string(meshes[1], NODE_MESH_NAME, "");
        w.u8(meshes[1], MESH_DEFAULT_HIDDEN, 0);
        Model::parse(&w.save()).expect("a model")
    }

    /// `ReadObjectBlueprint` (0x00595E90) shall gather the model's mesh files from its own name (6005) where it has
    /// one and then its list (6306), and `ReadMeshBlueprint` (0x00594D40) shall give a mesh node the index of the file
    /// its MMHNodeMeshName (6307) names in any case, the first for a node that names none; a node with no mesh has
    /// neither an index nor a file.
    #[test]
    fn read_mesh_blueprint_0x00594d40_resolves_each_mesh_nodes_file_among_the_models() {
        let model = two_mesh_model();
        assert_eq!(model.mesh_file(), "");
        assert_eq!(model.mesh_files(), ["first.msh", "Second.msh"]);
        let kinds: Vec<NodeKind> = model.nodes().iter().map(|n| n.kind).collect();
        assert_eq!(kinds, [NodeKind::Mesh, NodeKind::Cloth, NodeKind::Mesh]);

        assert_eq!(
            (model.mesh_index(0), model.mesh_file_for(0)),
            (Some(1), Some("Second.msh"))
        );
        assert_eq!(
            (model.mesh_index(2), model.mesh_file_for(2)),
            (Some(0), Some("first.msh"))
        );
        assert_eq!((model.mesh_index(1), model.mesh_file_for(1)), (None, None));
        assert_eq!((model.mesh_index(3), model.mesh_file_for(3)), (None, None));
        // The nodes' own chunks are as they were: the file is beside them, not in their place.
        assert_eq!(
            model.nodes()[0].mesh.as_ref().map(|m| m.chunk.as_str()),
            Some("ring_chunk")
        );
    }

    /// MMHMeshDefaultHidden (6346) shall be given for the mesh node that sets it and for no other node
    /// (`ReadMeshBlueprint` 0x00594D40 reads it into the mesh's blueprint alone).
    #[test]
    fn read_mesh_blueprint_0x00594d40_marks_the_mesh_node_made_hidden() {
        let model = two_mesh_model();
        assert!(model.mesh_default_hidden(0));
        assert!(!model.mesh_default_hidden(1));
        assert!(!model.mesh_default_hidden(2));
        assert!(!model.mesh_default_hidden(3));
    }

    /// `ReadClothBlueprint` (0x005918A0) shall give a cloth node its MMHMeshCastRuntimeShadow (6176) and the mask of
    /// its MMHShapeCollisionMask fields, each group's bit with bit 31 beside them; a node that is no cloth has neither.
    #[test]
    fn read_cloth_blueprint_0x005918a0_gives_a_cloth_its_shadow_flag_and_collision_mask() {
        let model = two_mesh_model();
        assert!(model.cloth_casts_runtime_shadow(1));
        assert_eq!(
            model.cloth_collision_mask(1),
            Some(collision::ITEMS | collision::STATIC_GEOMETRY | collision::ANY)
        );
        assert!(!model.cloth_casts_runtime_shadow(0));
        assert_eq!(model.cloth_collision_mask(0), None);
        assert_eq!(model.cloth_collision_mask(3), None);
    }

    /// A model with one mesh file and no list shall have that file alone, every mesh node's.
    #[test]
    fn read_object_blueprint_0x00595e90_gives_a_one_mesh_model_its_own_file() {
        let mut w = Writer::new("MMH ", "V0.1");
        let leaf = w.add_template("node", &[FieldSpec::scalar(MMH_NAME, Type::String)]);
        let mesh = w.add_template(
            "mshh",
            &[
                FieldSpec::scalar(MMH_NAME, Type::String),
                FieldSpec::scalar(MESH_GROUP_NAME, Type::String),
                FieldSpec::of_struct(CHILDREN, leaf, LIST),
            ],
        );
        let root = w.root(
            "mdlh",
            &[
                FieldSpec::scalar(MMH_NAME, Type::String),
                FieldSpec::scalar(MODEL_MESH_FILE, Type::String),
                FieldSpec::of_struct(CHILDREN, mesh, LIST),
            ],
        );
        w.string(root, MMH_NAME, "body");
        w.string(root, MODEL_MESH_FILE, "body.msh");
        let node = w.structs(root, CHILDREN, 1)[0];
        w.string(node, MMH_NAME, "torso");
        w.string(node, MESH_GROUP_NAME, "torso_chunk");
        let model = Model::parse(&w.save()).expect("a model");
        assert_eq!(model.mesh_file(), "body.msh");
        assert_eq!(model.mesh_files(), ["body.msh"]);
        assert_eq!(
            (model.mesh_index(0), model.mesh_file_for(0)),
            (Some(0), Some("body.msh"))
        );
        assert!(!model.mesh_default_hidden(0));
    }

    #[test]
    fn anim_target_of_extracts_valid_transform_xprt_prefix() {
        let export = |name: &str, controller_index| fmt_model::Export {
            name: name.to_owned(),
            controller_type: 0,
            variable_type: 1,
            controller_index,
        };
        assert_eq!(
            anim_target_of(&[
                export("glow_agemapcolormultiplier", 0),
                export("ignored_translation", u32::MAX),
                export("P_Portcullis_01_translation", 3),
                export("p_portcullis_01_rotation", 2),
            ]),
            Some("p_portcullis_01".to_owned())
        );
        assert_eq!(
            anim_target_of(&[export("doorlow_rotation", 1)]),
            Some("doorlow".to_owned())
        );
        assert_eq!(anim_target_of(&[export("birthrate", 0)]), None);
    }
}
