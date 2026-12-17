use super::cloth::*;
use super::reader::*;
use super::*;
use crate::gff4::GENERIC;
use crate::mesh;
use crate::mesh::tests::{
    At, F32, GENERIC_REFS, Gff, QUATERNION, S32, STRING, U8, U32, VECTOR3, VECTOR4, chunk, chunk_templates, declarator,
};

/// The templates of a model file the tests make.
struct Templates {
    root: u16,
    node: u16,
    mesh: u16,
    trsl: u16,
    rota: u16,
    scal: u16,
    xprt: u16,
}

fn templates(g: &mut Gff) -> Templates {
    let root = g.template(
        *b"mmh ",
        &[
            (MMH_NAME, STRING, 0),
            (MODEL_MESH_FILE, STRING, 0),
            (TOTAL_BONES, U32, 0),
            (CHILDREN, GENERIC, GENERIC_REFS),
        ],
    );
    let node = g.template(
        *b"node",
        &[
            (MMH_NAME, STRING, 0),
            (BONE_INDEX, S32, 0),
            (SOUND_MATERIAL, U8, 0),
            (CHILDREN, GENERIC, GENERIC_REFS),
        ],
    );
    let mesh = g.template(
        *b"mshh",
        &[
            (MMH_NAME, STRING, 0),
            (MESH_GROUP_NAME, STRING, 0),
            (MATERIAL_OBJECT, STRING, 0),
            (NODE_ID, STRING, 0),
            (BONES_USED, U32, gff4::LIST),
            (MESH_CUT_AWAY, U8, 0),
            (CHILDREN, GENERIC, GENERIC_REFS),
        ],
    );
    let trsl = g.template(*b"trsl", &[(TRANSLATION, VECTOR3, 0)]);
    let rota = g.template(*b"rota", &[(ROTATION, QUATERNION, 0)]);
    let scal = g.template(*b"scal", &[(SCALE, F32, 0)]);
    let xprt = g.template(*b"xprt", &[(EXPORT_NAME, STRING, 0), (EXPORT_CONTROLLER_TYPE, U32, 0)]);
    Templates {
        root,
        node,
        mesh,
        trsl,
        rota,
        scal,
        xprt,
    }
}

/// A model of a bone node "root" (bone 1 of 3, sound material 7) turned and moved and scaled, exporting
/// "root_rotation", with a mesh node "body" under it and a child that is no node.
fn model() -> Vec<u8> {
    let mut g = Gff::new(*b"MMH ");
    let t = templates(&mut g);
    let root = g.add(t.root);
    g.string(root, MMH_NAME, "a_model");
    g.string(root, MODEL_MESH_FILE, "a_model.msh");
    g.u32(root, TOTAL_BONES, 3);
    let bone = g.add(t.node);
    g.string(bone, MMH_NAME, "root");
    g.u32(bone, BONE_INDEX, 1);
    g.put(bone, SOUND_MATERIAL, &[7]);
    let trsl = g.add(t.trsl);
    g.f32s(trsl, TRANSLATION, &[1.0, 2.0, 3.0, 0.0]);
    let rota = g.add(t.rota);
    g.f32s(rota, ROTATION, &[0.0, 0.0, 1.0, 0.0]);
    let scal = g.add(t.scal);
    g.f32s(scal, SCALE, &[2.0]);
    let xprt = g.add(t.xprt);
    g.string(xprt, EXPORT_NAME, "root_rotation");
    g.u32(xprt, EXPORT_CONTROLLER_TYPE, 8);
    let body = g.add(t.mesh);
    g.string(body, MMH_NAME, "body");
    g.string(body, MESH_GROUP_NAME, "body_chunk");
    g.string(body, MATERIAL_OBJECT, "skin");
    g.string(body, NODE_ID, "part_1");
    g.list(
        body,
        BONES_USED,
        2,
        &[1u32, 0].iter().flat_map(|b| b.to_le_bytes()).collect::<Vec<_>>(),
    );
    g.put(body, MESH_CUT_AWAY, &[1]);
    g.generic_refs(body, CHILDREN, &[]);
    g.generic_refs(bone, CHILDREN, &[trsl, rota, scal, xprt, body]);
    g.generic_refs(root, CHILDREN, &[bone]);
    g.bytes()
}

/// The nodes shall be read in the file's order, each before its children, with its parent and children, its
/// own transform from its `trsl`, `rota` and `scal`, its exports, and a mesh node's chunk, material, id, bones and
/// flags; a bone's node shall be found by its index, a bone no node carries shall have none.
#[test]
fn the_tree_reads_with_transforms_bones_and_meshes() {
    let h = read(&model()).unwrap();
    assert_eq!(
        (h.name.as_str(), h.mesh_file.as_str(), h.total_bones),
        ("a_model", "a_model.msh", 3)
    );
    let [root, body] = h.nodes.as_slice() else {
        panic!("two nodes")
    };
    assert_eq!(
        (root.name.as_str(), root.kind, root.parent),
        ("root", NodeKind::Node, None)
    );
    assert_eq!(root.children, vec![1]);
    assert_eq!(
        (root.translation, root.rotation, root.scale),
        ([1.0, 2.0, 3.0], [0.0, 0.0, 1.0, 0.0], Some(2.0))
    );
    assert_eq!((root.bone, root.sound_material), (Some(1), Some(7)));
    assert_eq!(root.exports[0].name, "root_rotation");
    assert_eq!(root.exports[0].controller_type, 8);
    assert_eq!((body.kind, body.parent, body.bone), (NodeKind::Mesh, Some(0), None));
    assert_eq!(
        (body.translation, body.rotation, body.scale),
        ([0.0; 3], [0.0, 0.0, 0.0, 1.0], None)
    );
    let mesh = body.mesh.as_ref().unwrap();
    assert_eq!(
        (mesh.chunk.as_str(), mesh.material.as_str(), mesh.part.as_str()),
        ("body_chunk", "skin", "part_1")
    );
    assert_eq!(mesh.bones_used, vec![1, 0]);
    assert!(mesh.cut_away && !mesh.use_variation_tint && !mesh.casts_runtime_shadow);
    assert_eq!(h.bones().collect::<Vec<_>>(), vec![None, Some(0), None]);
    assert_eq!(h.sound_material(), 7);
}

#[test]
fn proof_mesh_cut_away_reads_only_the_first_byte() {
    // ModelHierarchyReader::ReadMeshBlueprint (0x00594D40) uses ReadByte on the field
    // offset. The first byte of little-endian 256 is zero.
    let mut g = Gff::new(*b"MMH ");
    let t = templates(&mut g);
    let mesh = g.template(
        *b"mshh",
        &[
            (MMH_NAME, STRING, 0),
            (MESH_GROUP_NAME, STRING, 0),
            (MESH_CUT_AWAY, U32, 0),
            (CHILDREN, GENERIC, GENERIC_REFS),
        ],
    );
    let root = g.add(t.root);
    g.string(root, MMH_NAME, "room");
    g.string(root, MODEL_MESH_FILE, "room.msh");
    let wall = g.add(mesh);
    g.string(wall, MMH_NAME, "wall");
    g.string(wall, MESH_GROUP_NAME, "wall_chunk");
    g.u32(wall, MESH_CUT_AWAY, 256);
    g.generic_refs(wall, CHILDREN, &[]);
    g.generic_refs(root, CHILDREN, &[wall]);
    let hierarchy = read(&g.bytes()).unwrap();
    assert!(!hierarchy.nodes[0].mesh.as_ref().unwrap().cut_away);
    g.u32(wall, MESH_CUT_AWAY, 257);
    assert!(read(&g.bytes()).unwrap().nodes[0].mesh.as_ref().unwrap().cut_away);
}

/// A model whose top node holds a `bbox` of corners at -1 and 1 and a mesh node holding one at -2 and 2, and,
/// where `last`, one at -3 and 3 after the mesh node; the model's box as read.
fn boxed(last: bool) -> [[f32; 4]; 2] {
    let mut g = Gff::new(*b"MMH ");
    let t = templates(&mut g);
    let bbox = g.template(
        *b"bbox",
        &[(BOUNDING_BOX_MIN, VECTOR4, 0), (BOUNDING_BOX_MAX, VECTOR4, 0)],
    );
    let a_box = |g: &mut Gff, low: f32, high: f32| {
        let b = g.add(bbox);
        g.f32s(b, BOUNDING_BOX_MIN, &[low, low, low, 1.0]);
        g.f32s(b, BOUNDING_BOX_MAX, &[high, high, high, 1.0]);
        b
    };
    let root = g.add(t.root);
    g.string(root, MODEL_MESH_FILE, "boxed.msh");
    let top = g.add(t.node);
    g.string(top, MMH_NAME, "GOB");
    let mesh = g.add(t.mesh);
    g.string(mesh, MMH_NAME, "mesh");
    let first = a_box(&mut g, -1.0, 1.0);
    let inner = a_box(&mut g, -2.0, 2.0);
    g.generic_refs(mesh, CHILDREN, &[inner]);
    let mut children = vec![first, mesh];
    if last {
        children.push(a_box(&mut g, -3.0, 3.0));
    }
    g.generic_refs(top, CHILDREN, &children);
    g.generic_refs(root, CHILDREN, &[top]);
    read(&g.bytes()).unwrap().bounding_box
}

/// `ReadNodeBoundingBox` (0x0058D2F0): the model's box shall be the last `bbox` its readers meet, a node's children
/// read in the file's order and a child node read whole where it is met; a model with none shall keep the
/// blueprint's zeros (0x00568A30).
#[test]
fn the_box_is_the_last_bbox_met() {
    assert_eq!(boxed(false), [[-2.0, -2.0, -2.0, 1.0], [2.0, 2.0, 2.0, 1.0]]);
    assert_eq!(boxed(true), [[-3.0, -3.0, -3.0, 1.0], [3.0, 3.0, 3.0, 1.0]]);
    assert_eq!(read(&model()).unwrap().bounding_box, [[0.0; 4]; 2]);
}

#[test]
fn a_bbox_with_node_fields_keeps_its_nodes_but_its_descendants_do_not_set_the_box() {
    let mut g = Gff::new(*b"MMH ");
    let t = templates(&mut g);
    let bbox = g.template(
        *b"bbox",
        &[
            (MMH_NAME, STRING, 0),
            (CHILDREN, GENERIC, GENERIC_REFS),
            (BOUNDING_BOX_MIN, VECTOR4, 0),
            (BOUNDING_BOX_MAX, VECTOR4, 0),
        ],
    );
    let root = g.add(t.root);
    let top = g.add(t.node);
    let outer = g.add(bbox);
    let child = g.add(t.node);
    let inner = g.add(bbox);
    g.f32s(outer, BOUNDING_BOX_MIN, &[-1.0, -1.0, -1.0, 1.0]);
    g.f32s(outer, BOUNDING_BOX_MAX, &[1.0, 1.0, 1.0, 1.0]);
    g.f32s(inner, BOUNDING_BOX_MIN, &[-2.0, -2.0, -2.0, 1.0]);
    g.f32s(inner, BOUNDING_BOX_MAX, &[2.0, 2.0, 2.0, 1.0]);
    g.generic_refs(root, CHILDREN, &[top]);
    g.generic_refs(top, CHILDREN, &[outer]);
    g.generic_refs(outer, CHILDREN, &[child]);
    g.generic_refs(child, CHILDREN, &[inner]);
    let hierarchy = read(&g.bytes()).unwrap();
    assert_eq!(hierarchy.nodes.len(), 4);
    assert_eq!(hierarchy.nodes[1].children, [2]);
    assert_eq!(hierarchy.nodes[2].children, [3]);
    assert_eq!(hierarchy.bounding_box, [[-1.0, -1.0, -1.0, 1.0], [1.0, 1.0, 1.0, 1.0]]);
}

/// A tree deeper than [`NODES_DEEP`] shall be cut there: a chain of nodes each under the last is read to that
/// depth and no further.
#[test]
fn a_tree_too_deep_is_cut() {
    let mut g = Gff::new(*b"MMH ");
    let t = templates(&mut g);
    let root = g.add(t.root);
    let chain: Vec<At> = (0..NODES_DEEP + 5).map(|_| g.add(t.node)).collect();
    for pair in chain.windows(2) {
        g.string(pair[0], MMH_NAME, "link");
        g.generic_refs(pair[0], CHILDREN, &[pair[1]]);
    }
    let last = chain[chain.len() - 1];
    g.string(last, MMH_NAME, "link");
    g.generic_refs(last, CHILDREN, &[]);
    g.string(root, MODEL_MESH_FILE, "deep.msh");
    g.generic_refs(root, CHILDREN, &[chain[0]]);
    assert_eq!(read(&g.bytes()).unwrap().nodes.len(), NODES_DEEP + 1);
}

/// Bytes that are no GFF4, are cut short, or whose top struct names no mesh file shall be refused.
#[test]
fn no_model_is_refused() {
    let whole = model();
    assert!(read(&whole[..24]).is_err());
    let mut g = Gff::new(*b"MMH ");
    let top = g.template(*b"mmh ", &[(MMH_NAME, STRING, 0)]);
    g.add(top);
    assert!(read(&g.bytes()).is_err());
}

/// A cloth node's parameters shall be read from its fields, a whole number standing for a real, its flags as bits
/// in their fields' order, its attachments from its `catl`'s children (a missing local place none), and its mesh
/// at rest from its `msgr` child, read as a mesh chunk is.
#[test]
fn a_cloth_reads_its_parameters_attachments_and_mesh_at_rest() {
    let mut g = Gff::new(*b"MMH ");
    let t = templates(&mut g);
    let mut cloth_fields = vec![
        (MMH_NAME, STRING, 0),
        (MATERIAL_OBJECT, STRING, 0),
        (CLOTH_THICKNESS, F32, 0),
        (CLOTH_THICKNESS + 1, U32, 0),
        (CLOTH_SOLVER_ITERATIONS, U32, 0),
        (CLOTH_EXTERNAL_ACCELERATION, VECTOR3, 0),
        (CHILDREN, GENERIC, GENERIC_REFS),
    ];
    cloth_fields.extend((0..CLOTH_FLAGS).map(|i| (CLOTH_FLAG_FIRST + i, U8, 0)));
    let cloth_template = g.template(*b"nclt", &cloth_fields);
    let catl = g.template(*b"catl", &[(CHILDREN, GENERIC, GENERIC_REFS)]);
    let att = g.template(
        *b"att ",
        &[
            (CLOTH_ATTACHMENT_TYPE, U32, 0),
            (CLOTH_ATTACHMENT_TWO_WAY, U8, 0),
            (CLOTH_ATTACHMENT_SHAPE, STRING, 0),
            (CLOTH_ATTACHMENT_VERTEX, U32, 0),
        ],
    );
    let parts = chunk_templates(&mut g, &[]);
    let msgr = g.template(
        *b"msgr",
        &[
            (2, STRING, 0),
            (8000, U32, 0),
            (mesh::CHUNK_VERTEX_COUNT, U32, 0),
            (8002, U32, 0),
            (8025, parts.0, mesh::tests::STRUCT_REFS),
            (mesh::MESH_VERTICES, U8, gff4::LIST),
            (mesh::MESH_INDICES, U8, gff4::LIST),
        ],
    );
    let root = g.add(t.root);
    g.string(root, MODEL_MESH_FILE, "banner.msh");
    let cloth = g.add(cloth_template);
    g.string(cloth, MMH_NAME, "banner");
    g.string(cloth, MATERIAL_OBJECT, "Banners");
    g.f32s(cloth, CLOTH_THICKNESS, &[0.5]);
    g.u32(cloth, CLOTH_THICKNESS + 1, 3);
    g.f32s(cloth, CLOTH_EXTERNAL_ACCELERATION, &[0.0, 0.0, -9.8, 0.0]);
    g.put(cloth, CLOTH_FLAG_FIRST + 5, &[1]);
    g.put(cloth, CLOTH_FLAG_FIRST + 8, &[1]);
    let held = g.add(att);
    g.u32(held, CLOTH_ATTACHMENT_TYPE, 1);
    g.put(held, CLOTH_ATTACHMENT_TWO_WAY, &[1]);
    g.string(held, CLOTH_ATTACHMENT_SHAPE, "pole");
    g.u32(held, CLOTH_ATTACHMENT_VERTEX, 2);
    let list = g.add(catl);
    g.generic_refs(list, CHILDREN, &[held]);
    let position = declarator(
        &mut g,
        parts.0,
        mesh::Format::Float3 as u32,
        mesh::Usage::Position as u32,
        0,
        0,
    );
    let group = g.add(msgr);
    g.u32(group, 8000, 12);
    g.u32(group, mesh::CHUNK_VERTEX_COUNT, 1);
    g.u32(group, 8002, 1);
    g.refs(group, 8025, &[position]);
    let vertex: Vec<u8> = [1.0f32, 2.0, 3.0].iter().flat_map(|f| f.to_le_bytes()).collect();
    g.list(group, mesh::MESH_VERTICES, vertex.len() as u32, &vertex);
    g.list(group, mesh::MESH_INDICES, 2, &[0, 0]);
    g.generic_refs(cloth, CHILDREN, &[list, group]);
    g.generic_refs(root, CHILDREN, &[cloth]);
    let h = read(&g.bytes()).unwrap();
    let c = h.nodes[0].cloth.as_ref().expect("a cloth");
    assert_eq!((c.material.as_str(), c.thickness, c.density), ("Banners", 0.5, 3.0));
    assert_eq!((c.solver_iterations, c.external_acceleration), (0, [0.0, 0.0, -9.8]));
    assert_eq!(c.flags, Cloth::GRAVITY | Cloth::DAMPING);
    assert_eq!(
        c.attachments,
        vec![ClothAttachment {
            kind: 1,
            two_way: true,
            tearable: false,
            shape: "pole".into(),
            vertex: 2,
            local_position: None,
        }]
    );
    let rest = c.rest.as_ref().expect("a mesh at rest");
    let element = rest.find(mesh::Usage::Position, 0).unwrap();
    assert_eq!(rest.floats(element), Some(vec![[1.0, 2.0, 3.0, 1.0]]));
    assert_eq!(rest.indices(), vec![0]);
}

/// A mesh group whose vertex count is the file's null is none, and the cloth then has no mesh at rest.
#[test]
fn an_unused_mesh_group_is_no_mesh_at_rest() {
    let mut g = Gff::new(*b"MMH ");
    let t = templates(&mut g);
    let cloth_template = g.template(*b"nclt", &[(MMH_NAME, STRING, 0), (CHILDREN, GENERIC, GENERIC_REFS)]);
    let msgr = g.template(*b"msgr", &[(mesh::CHUNK_VERTEX_COUNT, U32, 0)]);
    let root = g.add(t.root);
    g.string(root, MODEL_MESH_FILE, "banner.msh");
    let cloth = g.add(cloth_template);
    g.string(cloth, MMH_NAME, "banner");
    let group = g.add(msgr);
    g.u32(group, mesh::CHUNK_VERTEX_COUNT, gff4::NULL);
    g.generic_refs(cloth, CHILDREN, &[group]);
    g.generic_refs(root, CHILDREN, &[cloth]);
    let h = read(&g.bytes()).unwrap();
    assert_eq!(h.nodes[0].cloth.as_ref().map(|c| c.rest.is_none()), Some(true));
}

/// A cloth's child that is no `msgr` shall give no mesh at rest, though it hold a chunk's fields and lists.
#[test]
fn a_child_that_is_no_mesh_group_is_no_mesh_at_rest() {
    let mut g = Gff::new(*b"MMH ");
    let t = templates(&mut g);
    let cloth_template = g.template(*b"nclt", &[(MMH_NAME, STRING, 0), (CHILDREN, GENERIC, GENERIC_REFS)]);
    let parts = chunk_templates(
        &mut g,
        &[
            (mesh::MESH_VERTICES, U8, gff4::LIST),
            (mesh::MESH_INDICES, U8, gff4::LIST),
        ],
    );
    let root = g.add(t.root);
    g.string(root, MODEL_MESH_FILE, "banner.msh");
    let cloth = g.add(cloth_template);
    g.string(cloth, MMH_NAME, "banner");
    let position = declarator(
        &mut g,
        parts.0,
        mesh::Format::Float1 as u32,
        mesh::Usage::Position as u32,
        0,
        0,
    );
    let group = chunk(&mut g, parts, "rest", [4, 1, 0, 0, 0, 0, 0, 0, 1, 0], &[position]);
    g.list(group, mesh::MESH_VERTICES, 4, &1.0f32.to_le_bytes());
    g.list(group, mesh::MESH_INDICES, 0, &[]);
    g.generic_refs(cloth, CHILDREN, &[group]);
    g.generic_refs(root, CHILDREN, &[cloth]);
    let h = read(&g.bytes()).unwrap();
    assert_eq!(h.nodes[0].cloth.as_ref().map(|c| c.rest.is_none()), Some(true));
}

#[test]
fn node_kind_round_trips_known_and_unknown_labels() {
    let known = [
        ("node", NodeKind::Node),
        ("mshh", NodeKind::Mesh),
        ("nplt", NodeKind::Light),
        ("nalt", NodeKind::AmbientLight),
        ("nlpr", NodeKind::LightProbe),
        ("nemt", NodeKind::Emitter),
        ("nemg", NodeKind::EmitterGroup),
        ("emtg", NodeKind::EmitterTarget),
        ("crst", NodeKind::Crust),
        ("nclt", NodeKind::Cloth),
        ("wtrl", NodeKind::WeaponTrail),
        ("usrp", NodeKind::UsePoint),
        ("snap", NodeKind::SnapPoint),
        ("ntrn", NodeKind::Terrain),
    ];
    for (label, kind) in known {
        assert_eq!(NodeKind::from_label(label), kind);
        assert_eq!(kind.as_str(), label);
    }
    let other = NodeKind::from_label("colh");
    assert_eq!(other, NodeKind::Other(*b"colh"));
    assert_eq!(other.as_str(), "colh");
}
