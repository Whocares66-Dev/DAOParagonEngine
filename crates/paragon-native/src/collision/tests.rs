//! Unit tests for [`super::Collision`], split by domain with shared synthetic asset builders here.

mod kinematic_props;
mod sound_and_rays;
mod sweeps;
mod trees;

use super::{Collision, TreeActor, TreeObject};
use std::sync::Arc;

/// The groups mask `SpeedTreeInstance::CreatePhysicsActor` 0x005313E0 gives every shape of a tree (0x0053167B).
const TREE_MASK: u32 = 0x0100_1020;

/// GFF4 field flags (DAOLib dao/core/Gff4.h `kList`, `kStruct`) and element types (`Type`).
const LIST: u32 = 0x8000;
const STRUCT: u32 = 0x4000;
const REFERENCE: u32 = 0x2000;
const GENERIC: u32 = 0xFFFF;
const U8: u32 = 0;
const U32: u32 = 4;
const F32: u32 = 8;
const VECTOR3: u32 = 10;
const QUATERNION: u32 = 13;
const T_STRING: u32 = 14;
/// A string's or a list's slot that holds none.
const NULL: u32 = 0xFFFF_FFFF;

/// A .phy's labels (DAOLib dao/core/Collision.cpp): a shape's MMHShapeType, rotation (x, y, z, w), position,
/// MMHShapeCollisionMaskPlaceables and MaskStaticGeometry, its type struct with a box's half-extents and a sphere's
/// or capsule's radius and a capsule's height, and a node's children.
const SHAPE_TYPE: u32 = 0x17AA; // 0x00589DFE
const ROTATION: u32 = 6060;
const POSITION: u32 = 6061;
const MASK_PLACEABLES: u32 = 0x17B3; // 0x0058A057
const MASK_STATIC: u32 = 6069;
const BOX_DIM: u32 = 6071;
const RADIUS: u32 = 6072;
const HEIGHT: u32 = 6073;
const TYPE_STRUCT: u32 = 0x1B56; // 0x0058A2BF
const CHILDREN: u32 = 6999;

/// The fields of a `.mmh` node `ReadPHYShape` 0x00589DB0's callers read (a `.phy` shape's are above).
const MMH_NAME: u32 = 6000;
const MODEL_MESH_FILE: u32 = 6005;
/// MMHNodeSoundMaterial, which the loader keeps as the node blueprint's byte +0x108 (0x00595701, 0x00595747).
const NODE_SOUND_MATERIAL: u32 = 6330;

/// MMHShapeType's values (DAOLib `collision::Kind`).
const SPHERE: u32 = 1;
const BOX: u32 = 2;
const CAPSULE: u32 = 3;

/// The groups bits the two mask flags give a shape (DAOLib `kPlaceables`, `kStaticGeometry`), and one neither gives.
const PLACEABLES: u32 = 0x4;
const STATIC_GEOMETRY: u32 = 0x20;
const CREATURES: u32 = 0x10;

/// No turn, and a quarter turn about z (x to y), as quaternions (x, y, z, w).
const UNTURNED: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const QUARTER_Z: [f32; 4] = [
    0.0,
    0.0,
    std::f32::consts::FRAC_1_SQRT_2,
    std::f32::consts::FRAC_1_SQRT_2,
];

/// A `.phy` cobj's MMHNodeCollisionObjType (DAOLib dao/core/Collision.cpp `kObjType`) and its two shipped values,
/// the actor's type (`PhysicsActor` +0x40): 1 kinematic (`IsKinematic` 0x0081F0D0), 2 static (`IsStatic` 0x0081F0E0).
const OBJ_TYPE: u32 = 6057;
const KINEMATIC: u32 = 1;
const STATIC: u32 = 2;

/// A struct template of a test file: its label, its fields (id, type | flags << 16, offset) and its size.
type Template = (&'static [u8; 4], Vec<(u32, u32, u32)>, u32);

/// One shape of a test .phy: its type, its groups bit (PLACEABLES or STATIC_GEOMETRY), its position and rotation in
/// the model, a box's half-extents, and a sphere's or capsule's radius and a capsule's height.
#[derive(Clone, Copy)]
struct Part {
    kind: u32,
    bit: u32,
    position: [f32; 3],
    rotation: [f32; 4],
    dims: [f32; 3],
    radius: f32,
    height: f32,
}

fn object(kind: i32, position: [f32; 3], dimensions: [f32; 3], angles: [f32; 3]) -> TreeObject {
    TreeObject {
        kind,
        position,
        dimensions,
        angles,
    }
}

fn tree(objects: Vec<TreeObject>, at: [f32; 3], yaw: f32, scale: f32) -> TreeActor {
    TreeActor {
        objects: Arc::new(objects),
        at,
        yaw,
        scale,
    }
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

fn near3(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| near(*x, y))
}

fn is_near(met: Option<f32>, x: f32) -> bool {
    met.is_some_and(|m| near(m, x))
}

/// An unturned box of the half-extents `dims` at `position`.
fn box_part(bit: u32, position: [f32; 3], dims: [f32; 3]) -> Part {
    Part {
        kind: BOX,
        bit,
        position,
        rotation: UNTURNED,
        dims,
        radius: 0.0,
        height: 0.0,
    }
}

/// A sphere (`height` unused) or capsule of the placeables' bit at `position`.
fn round_part(kind: u32, position: [f32; 3], radius: f32, height: f32) -> Part {
    Part {
        kind,
        bit: PLACEABLES,
        position,
        rotation: UNTURNED,
        dims: [0.0; 3],
        radius,
        height,
    }
}

/// A cube of half a metre each way, of the placeables' bit, at `position` in the model.
fn cube(position: [f32; 3]) -> Part {
    box_part(PLACEABLES, position, [0.5, 0.5, 0.5])
}

/// A sphere of radius 1 per centre, each a tree of its own (static shapes of the trees' mask).
fn spheres(scene: &mut Collision, centres: &[[f32; 3]]) {
    let trees: Vec<TreeActor> = centres
        .iter()
        .map(|&at| tree(vec![object(0, [0.0; 3], [1.0, 0.0, 0.0], [0.0; 3])], at, 0.0, 1.0))
        .collect();
    assert_eq!(scene.add_trees(&trees), centres.len());
}

/// A model's .phy as the game lays a GFF4 file out: the header, the templates (label, field count, fields' offset,
/// size), their fields (id, type | flags << 16, offset), then the data: the top node, whose children list holds
/// `parts` in order, each a `shap` with its type struct in place.
fn phy(parts: &[Part]) -> Vec<u8> {
    type Field = (u32, u32, u32);
    let node: &[Field] = &[(CHILDREN, 1 | ((LIST | STRUCT) << 16), 0)];
    let shap: &[Field] = &[
        (SHAPE_TYPE, U32, 0),
        (MASK_PLACEABLES, U8, 4),
        (MASK_STATIC, U8, 5),
        (POSITION, VECTOR3, 8),
        (ROTATION, QUATERNION, 20),
        (TYPE_STRUCT, 2 | (STRUCT << 16), 36),
    ];
    let size: &[Field] = &[(BOX_DIM, VECTOR3, 0), (RADIUS, F32, 12), (HEIGHT, F32, 16)];
    let templates: [(&[u8; 4], u32, &[Field]); 3] = [(b"node", 4, node), (b"shap", 56, shap), (b"boxs", 20, size)];

    let mut b = b"GFF V4.0PC  PHY V1.0".to_vec();
    b.extend_from_slice(&(templates.len() as u32).to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    let mut fields_at = 28 + 16 * templates.len();
    let mut fields = Vec::new();
    for (label, size, list) in templates {
        // The exe's writer lists a template's fields by label, their slots laid first (`MakeSortedStruct` 0x00A2B720).
        let mut list = list.to_vec();
        list.sort_by_key(|f| f.0);
        b.extend_from_slice(label);
        b.extend_from_slice(&(list.len() as u32).to_le_bytes());
        b.extend_from_slice(&(fields_at as u32).to_le_bytes());
        b.extend_from_slice(&size.to_le_bytes());
        for (id, kind, offset) in &list {
            for v in [id, kind, offset] {
                fields.extend_from_slice(&v.to_le_bytes());
            }
        }
        fields_at += 12 * list.len();
    }
    b.extend_from_slice(&fields);
    let data_at = b.len() as u32;
    b[24..28].copy_from_slice(&data_at.to_le_bytes());

    // The top node: its children list's offset in the data, then the list: its count and the shapes in place.
    b.extend_from_slice(&4u32.to_le_bytes());
    b.extend_from_slice(&(parts.len() as u32).to_le_bytes());
    for p in parts {
        b.extend_from_slice(&p.kind.to_le_bytes());
        b.extend_from_slice(&[u8::from(p.bit == PLACEABLES), u8::from(p.bit == STATIC_GEOMETRY), 0, 0]);
        let floats = p
            .position
            .iter()
            .chain(&p.rotation)
            .chain(&p.dims)
            .chain([&p.radius, &p.height]);
        for f in floats {
            b.extend_from_slice(&f.to_le_bytes());
        }
    }
    b
}

/// `parts` added to `scene` as one placeable at `at` turned by `turn` (x, y, z, w); its id.
fn placeable(scene: &mut Collision, parts: &[Part], at: [f32; 3], turn: [f32; 4]) -> u32 {
    scene
        .add_prop(&phy(parts), &[], at, turn)
        .expect("the placeable's shapes")
}

/// A GFF4 file of the given type, templates and data, as the game lays one out.
fn gff4(kind: [u8; 4], templates: &[Template], data: &[u8]) -> Vec<u8> {
    let mut file = b"GFF V4.0PC  ".to_vec();
    file.extend_from_slice(&kind);
    file.extend_from_slice(b"V1.0");
    file.extend_from_slice(&(templates.len() as u32).to_le_bytes());
    file.extend_from_slice(&0u32.to_le_bytes());
    let mut fields_at = 28 + 16 * templates.len();
    let mut fields = Vec::new();
    for (label, list, size) in templates {
        // The exe's writer lists a template's fields by label, their slots laid first (`MakeSortedStruct` 0x00A2B720).
        let mut list = list.clone();
        list.sort_by_key(|f| f.0);
        file.extend_from_slice(*label);
        file.extend_from_slice(&(list.len() as u32).to_le_bytes());
        file.extend_from_slice(&(fields_at as u32).to_le_bytes());
        file.extend_from_slice(&size.to_le_bytes());
        for (id, kind, offset) in &list {
            for v in [id, kind, offset] {
                fields.extend_from_slice(&v.to_le_bytes());
            }
        }
        fields_at += 12 * list.len();
    }
    file.extend_from_slice(&fields);
    let data_at = file.len() as u32;
    file[24..28].copy_from_slice(&data_at.to_le_bytes());
    file.extend_from_slice(data);
    file
}

/// A root's data whose one field is a list of one child, of template 1, which follows it at 16.
fn root_of_one_child(root: &[u32]) -> Vec<u8> {
    let mut data = Vec::new();
    for word in root {
        data.extend_from_slice(&word.to_le_bytes());
    }
    let list = data.len() as u32;
    let child = list + 12;
    for word in [1, 1 | (STRUCT << 16), child] {
        data.extend_from_slice(&word.to_le_bytes());
    }
    data
}

/// A GFF4 string as the data holds it: its count of characters, then the characters in UTF-16.
fn gff_string(text: &str) -> Vec<u8> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut bytes = (units.len() as u32).to_le_bytes().to_vec();
    for unit in units {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

/// A level (`.opf`) of one actor at the origin with one box, 1 m each way, of StaticGeometry: its userProperties
/// name actor record 0, which is the given one, or there is no record at all.
fn level(record: Option<[i32; 4]>) -> Collision {
    box_level(record, &[0])
}

fn box_level(record: Option<[i32; 4]>, centres: &[i32]) -> Collision {
    let actors: String = centres
        .iter()
        .map(|x| {
            format!(
                r#"<NxActorDesc hasBody="false" userProperties="0,0">
            <globalPose>1 0 0 0 1 0 0 0 1 {x} 0 0</globalPose>
            <NxBoxShapeDesc dimensions="1 1 1"><NxShapeDesc><NxGroupsMask bits0="32"/></NxShapeDesc></NxBoxShapeDesc>
            </NxActorDesc>"#
            )
        })
        .collect();
    let xml = format!(
        r#"<NXUSTREAM2><NxuPhysicsCollection sdkVersion="281" nxuVersion="103">
            <NxSceneDesc>{actors}</NxSceneDesc></NxuPhysicsCollection></NXUSTREAM2>"#
    );
    let mut bytes = vec![0; 4];
    bytes.extend_from_slice(&(xml.len() as u32).to_le_bytes());
    bytes.extend_from_slice(xml.as_bytes());
    bytes.extend_from_slice(&u32::from(record.is_some()).to_le_bytes());
    for value in record.into_iter().flatten() {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes.extend_from_slice(&0u32.to_le_bytes());
    let total = (bytes.len() as u32).to_le_bytes();
    bytes[..4].copy_from_slice(&total);
    let mut scene = Collision::new();
    assert!(scene.add_level(&bytes).expect("a level") > 0);
    scene
}

#[test]
fn static_sweep_initial_overlap_beats_later_hit() {
    let sweep = |scene: &Collision| scene.sweep_static([0.0; 3], 0.1, [4.0, 0.0, 0.0]).unwrap();
    let later = sweep(&box_level(None, &[3]));
    assert!(!later.starts_inside);
    assert!((later.t - 0.475).abs() < 1e-4);
    for centres in [&[0][..], &[0, 3], &[3, 0]] {
        let hit = sweep(&box_level(None, centres));
        assert!(hit.starts_inside, "boxes at {centres:?}, hit at {}", hit.t);
        assert_eq!(hit.t, 0.0);
        assert_eq!(hit.normal, [0.0, 0.0, 1.0]);
    }
}
