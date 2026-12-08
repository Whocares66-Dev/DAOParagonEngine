use super::{CHILDREN, Cloth, ClothAttachment, MATERIAL_OBJECT, NODE_ID, flag};
use crate::gff4::{self, Type};
use crate::mesh::{self, Chunk, number, word};

/// MMHClothThickness, the first of the cloth's eleven reals; the others follow it in [`Cloth`]'s order.
pub(super) const CLOTH_THICKNESS: u32 = 6195;
pub(super) const CLOTH_SOLVER_ITERATIONS: u32 = 6206;
pub(super) const CLOTH_EXTERNAL_ACCELERATION: u32 = 6207;
const CLOTH_WAKE_UP_COUNTER: u32 = 6208;
const CLOTH_SLEEP_LINEAR_VELOCITY: u32 = 6209;
/// MMHClothFlagPressure, the first of the cloth's fourteen flags.
pub(super) const CLOTH_FLAG_FIRST: u32 = 6211;
/// The cloth's flag fields, 6211 (pressure) to 6224 (COM damping).
pub(super) const CLOTH_FLAGS: u32 = 14;
pub(super) const CLOTH_ATTACHMENT_TYPE: u32 = 6225;
pub(super) const CLOTH_ATTACHMENT_TWO_WAY: u32 = 6227;
const CLOTH_ATTACHMENT_TEARABLE: u32 = 6228;
pub(super) const CLOTH_ATTACHMENT_SHAPE: u32 = 6229;
pub(super) const CLOTH_ATTACHMENT_VERTEX: u32 = 6230;
const CLOTH_ATTACHMENT_LOCAL_POS: u32 = 6231;
const CLOTH_MESH_GROUP: u32 = 6233;

impl Cloth {
    pub const PRESSURE: u32 = 1 << 0;
    pub const STATIC: u32 = 1 << 1;
    pub const DISABLE_COLLISION: u32 = 1 << 2;
    pub const SELF_COLLISION: u32 = 1 << 3;
    pub const VISUALIZATION: u32 = 1 << 4;
    pub const GRAVITY: u32 = 1 << 5;
    pub const BENDING: u32 = 1 << 6;
    pub const BENDING_ORTHO: u32 = 1 << 7;
    pub const DAMPING: u32 = 1 << 8;
    pub const COLLISION_TWO_WAY: u32 = 1 << 9;
    pub const TRIANGLE_COLLISION: u32 = 1 << 10;
    pub const TEARABLE: u32 = 1 << 11;
    pub const HARDWARE: u32 = 1 << 12;
    pub const COM_DAMPING: u32 = 1 << 13;
}
/// A real field the file may keep as a whole number; 0 where absent.
fn real(s: &gff4::Struct<'_>, label: u32) -> f32 {
    s.f32(label).unwrap_or_else(|| number(s, label).unwrap_or(0) as f32)
}
/// A field's first three floats where it has three and all are finite.
fn triple(s: &gff4::Struct<'_>, label: u32) -> Option<[f32; 3]> {
    let f = s.floats(label).filter(|f| f.len() >= 3)?;
    let three = [f[0], f[1], f[2]];
    three.iter().all(|v| v.is_finite()).then_some(three)
}

/// A cloth's mesh group: a chunk with its own vertex and index bytes. One that is no `msgr`, or whose vertex count is
/// 0 or the file's null (an unused MMHClothMeshGroupStruct), is none.
fn rest_of(group: &gff4::Struct<'_>) -> Option<Chunk> {
    let vertices = word(group, mesh::CHUNK_VERTEX_COUNT);
    if group.label() != "msgr" || vertices == gff4::NULL || vertices == 0 {
        return None;
    }
    let bytes_of = |label| group.list_bytes(label, Type::U8).unwrap_or_default();
    mesh::chunk_of(group, bytes_of(mesh::MESH_VERTICES), bytes_of(mesh::MESH_INDICES))
}

/// An `nclt` node's cloth. Its mesh at rest is the first child (not its `catl`) that is a whole mesh group, else its
/// MMHClothMeshGroupStruct field's (DAOLib #261: in `prp_bannerred_04_0.mmh` that field is all nulls and an `msgr`
/// child holds the mesh).
pub(super) fn cloth_of(s: &gff4::Struct<'_>) -> Cloth {
    let reals: [f32; 11] = std::array::from_fn(|i| real(s, CLOTH_THICKNESS + i as u32));
    let [
        thickness,
        density,
        bending_stiffness,
        stretching_stiffness,
        damping_coefficient,
        friction,
        pressure,
        tear_factor,
        collision_response_coefficient,
        attachment_response_coefficient,
        attachment_tear_factor,
    ] = reals;
    let mut cloth = Cloth {
        material: s.string(MATERIAL_OBJECT).unwrap_or_default(),
        part: s.string(NODE_ID).unwrap_or_default(),
        thickness,
        density,
        bending_stiffness,
        stretching_stiffness,
        damping_coefficient,
        friction,
        pressure,
        tear_factor,
        collision_response_coefficient,
        attachment_response_coefficient,
        attachment_tear_factor,
        solver_iterations: word(s, CLOTH_SOLVER_ITERATIONS),
        external_acceleration: triple(s, CLOTH_EXTERNAL_ACCELERATION).unwrap_or_default(),
        wake_up_counter: real(s, CLOTH_WAKE_UP_COUNTER),
        sleep_linear_velocity: real(s, CLOTH_SLEEP_LINEAR_VELOCITY),
        flags: (0..CLOTH_FLAGS)
            .filter(|&bit| flag(s, CLOTH_FLAG_FIRST + bit))
            .fold(0, |bits, bit| bits | (1 << bit)),
        ..Cloth::default()
    };
    let children = s.list(CHILDREN);
    for child in children.iter().flat_map(gff4::List::structs) {
        if child.label() == "catl" {
            if let Some(attachments) = child.list(CHILDREN) {
                cloth
                    .attachments
                    .extend(attachments.structs().map(|held| ClothAttachment {
                        kind: word(&held, CLOTH_ATTACHMENT_TYPE),
                        two_way: flag(&held, CLOTH_ATTACHMENT_TWO_WAY),
                        tearable: flag(&held, CLOTH_ATTACHMENT_TEARABLE),
                        shape: held.string(CLOTH_ATTACHMENT_SHAPE).unwrap_or_default(),
                        vertex: word(&held, CLOTH_ATTACHMENT_VERTEX),
                        local_position: triple(&held, CLOTH_ATTACHMENT_LOCAL_POS),
                    }));
            }
        } else if cloth.rest.is_none() {
            cloth.rest = rest_of(&child);
        }
    }
    if cloth.rest.is_none() {
        cloth.rest = s.child(CLOTH_MESH_GROUP).and_then(|group| rest_of(&group));
    }
    cloth
}
