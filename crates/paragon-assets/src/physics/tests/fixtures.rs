use super::{PhysicsShape, physics_shapes};

/// GFF4 field flags and element types (DAOLib dao/core/Gff4.h).
const LIST: u32 = 0x8000;
const STRUCT: u32 = 0x4000;
const REFERENCE: u32 = 0x2000;
const GENERIC: u32 = 0xFFFF;
const T_U8: u32 = 0;
const T_U32: u32 = 4;
const T_F32: u32 = 8;
pub(super) const T_VECTOR3: u32 = 10;
pub(super) const T_VECTOR4: u32 = 12;
pub(super) const T_QUATERNION: u32 = 13;

/// The fields `ReadPHYShape` asks, each by the address of its push.
pub(super) const TYPE: u32 = 0x17AA; // 0x00589DFE
pub(super) const POSITION: u32 = 0x17AD; // 0x00589E7C
pub(super) const ROTATION: u32 = 0x17AC; // 0x00589EBA
pub(super) const VOLUME: u32 = 0x1860; // 0x00589F10
pub(super) const ALLOW_EMITTER_SPAWN: u32 = 0x1864; // 0x00589F6A
pub(super) const MASK_ALL: u32 = 0x17AF; // 0x00589F99
pub(super) const MASK_NONE: u32 = 0x17B0; // 0x00589FCD
pub(super) const MASK_ITEMS: u32 = 0x17B1; // 0x00589FF9
pub(super) const MASK_CREATURES: u32 = 0x17B2; // 0x0058A025
pub(super) const MASK_PLACEABLES: u32 = 0x17B3; // 0x0058A057
pub(super) const MASK_TRIGGERS: u32 = 0x17B4; // 0x0058A08A
pub(super) const MASK_STATIC_GEOMETRY: u32 = 0x17B5; // 0x0058A0BD
pub(super) const MASK_NONWALKABLE: u32 = 0x17B6; // 0x0058A0F7
pub(super) const MASK_WALKABLE: u32 = 0x18A1; // 0x0058A123
pub(super) const MASK_WATER: u32 = 0x1885; // 0x0058A158
pub(super) const MASK_TERRAIN_WALL: u32 = 0x1897; // 0x0058A18D
pub(super) const FADEABLE: u32 = 0x186C; // 0x0058A1D3
const TYPE_STRUCT: u32 = 0x1B56; // 0x0058A2BF
pub(super) const RADIUS: u32 = 0x17B8; // 0x0058A37A, 0x0058A3D6
pub(super) const BOX_DIMENSIONS: u32 = 0x17B7; // case 2
pub(super) const HEIGHT: u32 = 0x17B9; // 0x0058A3A2
pub(super) const COOKED_STREAM: u32 = 0x17BD; // 0x0058A489
/// A node's children (MMHChildren), which `ReadPHYNode` 0x0058BA10 walks down to each `shap`.
pub(super) const CHILDREN: u32 = 6999;

/// A field's value in a test file.
pub(super) enum V {
    U8(u8),
    U32(u32),
    F32(f32),
    Floats(u32, Vec<f32>),
    Bytes(Vec<u8>),
}

pub(super) type Fields = Vec<(u32, V)>;

/// A struct laid out: its template's fields (id, type | flags << 16, offset), its bytes, and the byte lists its
/// slots (by their place in the bytes) are to point at.
struct Packed {
    fields: Vec<(u32, u32, u32)>,
    bytes: Vec<u8>,
    lists: Vec<(usize, Vec<u8>)>,
}

fn pack(fields: &[(u32, V)]) -> Packed {
    let mut p = Packed {
        fields: Vec::new(),
        bytes: Vec::new(),
        lists: Vec::new(),
    };
    for (id, v) in fields {
        let at = p.bytes.len();
        let kind = match v {
            V::U8(b) => {
                p.bytes.push(*b);
                T_U8
            }
            V::U32(n) => {
                p.bytes.extend_from_slice(&n.to_le_bytes());
                T_U32
            }
            V::F32(f) => {
                p.bytes.extend_from_slice(&f.to_le_bytes());
                T_F32
            }
            V::Floats(kind, floats) => {
                for f in floats {
                    p.bytes.extend_from_slice(&f.to_le_bytes());
                }
                *kind
            }
            V::Bytes(bytes) => {
                p.lists.push((at, bytes.clone()));
                p.bytes.extend_from_slice(&[0; 4]);
                T_U8 | (LIST << 16)
            }
        };
        p.fields.push((*id, kind, at as u32));
    }
    p
}

/// A `.phy` as the game lays a GFF4 out: a root whose children are the given `shap` structs, each with its own
/// fields and, where given, its type's struct (0x1B56) held in place with its own.
pub(super) fn phy(shapes: &[(Fields, Option<Fields>)]) -> Vec<u8> {
    let mut templates: Vec<(&[u8; 4], Vec<(u32, u32, u32)>, u32)> =
        vec![(b"root", vec![(CHILDREN, GENERIC | ((LIST | REFERENCE) << 16), 0)], 4)];
    let mut data = Vec::new();
    data.extend_from_slice(&4u32.to_le_bytes());
    data.extend_from_slice(&(shapes.len() as u32).to_le_bytes());
    let elements_at = data.len();
    data.resize(elements_at + 8 * shapes.len(), 0);
    for (i, (own, kind)) in shapes.iter().enumerate() {
        let template = templates.len() as u32;
        let mut shap = pack(own);
        let mut inner_template = None;
        if let Some(kind) = kind {
            let inner = pack(kind);
            let at = shap.bytes.len();
            shap.fields
                .push((TYPE_STRUCT, (template + 1) | (STRUCT << 16), at as u32));
            shap.lists.extend(inner.lists.into_iter().map(|(p, b)| (p + at, b)));
            shap.bytes.extend_from_slice(&inner.bytes);
            inner_template = Some((inner.fields, inner.bytes.len() as u32));
        }
        let start = data.len();
        let element = elements_at + 8 * i;
        data[element..element + 4].copy_from_slice(&(template | (STRUCT << 16)).to_le_bytes());
        data[element + 4..element + 8].copy_from_slice(&(start as u32).to_le_bytes());
        data.extend_from_slice(&shap.bytes);
        for (slot, bytes) in &shap.lists {
            let list = data.len() as u32;
            data.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            data.extend_from_slice(bytes);
            data[start + slot..start + slot + 4].copy_from_slice(&list.to_le_bytes());
        }
        templates.push((b"shap", shap.fields, shap.bytes.len() as u32));
        if let Some((fields, size)) = inner_template {
            templates.push((b"kind", fields, size));
        }
    }
    let mut file = b"GFF V4.0PC  PHY V1.0".to_vec();
    file.extend_from_slice(&(templates.len() as u32).to_le_bytes());
    file.extend_from_slice(&0u32.to_le_bytes());
    let mut fields_at = 28 + 16 * templates.len();
    let mut fields = Vec::new();
    for (label, list, size) in &mut templates {
        // The exe's writer lists a template's fields by label, their slots laid first (`MakeSortedStruct` 0x00A2B720).
        list.sort_by_key(|f| f.0);
        file.extend_from_slice(*label);
        file.extend_from_slice(&(list.len() as u32).to_le_bytes());
        file.extend_from_slice(&(fields_at as u32).to_le_bytes());
        file.extend_from_slice(&size.to_le_bytes());
        for (id, kind, offset) in list.iter() {
            for v in [id, kind, offset] {
                fields.extend_from_slice(&v.to_le_bytes());
            }
        }
        fields_at += 12 * list.len();
    }
    file.extend_from_slice(&fields);
    let data_at = file.len() as u32;
    file[24..28].copy_from_slice(&data_at.to_le_bytes());
    file.extend_from_slice(&data);
    file
}

/// A shape of a type with the given fields more, its type's struct there and empty.
pub(super) fn typed(kind: u32, more: Fields) -> (Fields, Option<Fields>) {
    let mut fields = vec![(TYPE, V::U32(kind))];
    fields.extend(more);
    (fields, Some(Vec::new()))
}

/// The one shape of a file of one sphere with the given fields more.
pub(super) fn sphere_with(more: Fields) -> PhysicsShape {
    let shapes = physics_shapes(&phy(&[typed(1, more)]));
    assert_eq!(shapes.len(), 1);
    shapes.into_iter().next().expect("the sphere")
}

/// The bits0 of a sphere with the given flag bytes.
pub(super) fn mask_of(flags: &[(u32, u8)]) -> u32 {
    sphere_with(flags.iter().map(|&(id, byte)| (id, V::U8(byte))).collect()).mask
}

/// PhysX 2's cooked triangle mesh as a mesh shape's 0x17BD holds it: "NXS" 1 "MESH", version 1, flags 8 (an index
/// a byte), the three height-field words, then four points and two triangles.
pub(super) fn cooked_square() -> Vec<u8> {
    let mut s = b"NXS\x01MESH".to_vec();
    s.extend_from_slice(&1u32.to_le_bytes());
    s.extend_from_slice(&8u32.to_le_bytes());
    s.extend_from_slice(&0.0f32.to_le_bytes());
    s.extend_from_slice(&255u32.to_le_bytes());
    s.extend_from_slice(&0.0f32.to_le_bytes());
    s.extend_from_slice(&4u32.to_le_bytes());
    s.extend_from_slice(&2u32.to_le_bytes());
    for point in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]] {
        for f in point {
            s.extend_from_slice(&f.to_le_bytes());
        }
    }
    s.extend_from_slice(&[0, 1, 2, 1, 3, 2]);
    s
}
