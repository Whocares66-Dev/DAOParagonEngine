use super::{CHILDREN, Cloth, ClothAttachment, MATERIAL_OBJECT, MESH_CAST_RUNTIME_SHADOW, NODE_ID, flag};
use crate::collision;
use crate::gff4::{self, Type};
use crate::mesh::{self, Chunk, number, word};

// Collision mask fields read by `ReadClothBlueprint` (0x005918A0).
const MASK_ALL: u32 = 6063;
const MASK_ITEMS: u32 = 6065;
const MASK_CREATURES: u32 = 6066;
const MASK_PLACEABLES: u32 = 6067;
const MASK_TRIGGERS: u32 = 6068;
const MASK_STATIC_GEOMETRY: u32 = 6069;
const MASK_NONWALKABLE: u32 = 6070;
const MASK_WATER: u32 = 6277;
const MASK_TERRAIN_WALL: u32 = 6295;
const MASK_WALKABLE: u32 = 6305;

/// MMHClothThickness, the first of the cloth's eleven reals; the others follow it in [`Cloth`]'s order.
pub(super) const CLOTH_THICKNESS: u32 = 6195;
pub(super) const CLOTH_SOLVER_ITERATIONS: u32 = 6206;
pub(super) const CLOTH_EXTERNAL_ACCELERATION: u32 = 6207;
const CLOTH_WAKE_UP_COUNTER: u32 = 6208;
const CLOTH_SLEEP_LINEAR_VELOCITY: u32 = 6209;
/// MMHClothFlagPressure, the first of the cloth's fourteen flags.
#[cfg(test)]
pub(super) const CLOTH_FLAG_FIRST: u32 = 6211;
/// The cloth's flag fields, 6211 (pressure) to 6224 (COM damping).
#[cfg(test)]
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
    // Bit 10 (0x400, NX_CLF_ATTACHMENT_TWOWAY) is unused in `ReadClothBlueprint` (0x005918A0).
    pub const TRIANGLE_COLLISION: u32 = 1 << 11;
    pub const TEARABLE: u32 = 1 << 12;
    pub const HARDWARE: u32 = 1 << 13;
    pub const COM_DAMPING: u32 = 1 << 14;
}

/// Mapping from `MMHClothFlag*` GFF4 field IDs (6211..=6224) to PhysX `NxClothFlag` bit masks (`ReadClothBlueprint`
/// 0x005918A0).
const CLOTH_FLAG_MAP: [(u32, u32); 14] = [
    (6211, Cloth::PRESSURE),
    (6212, Cloth::STATIC),
    (6213, Cloth::DISABLE_COLLISION),
    (6214, Cloth::SELF_COLLISION),
    (6215, Cloth::VISUALIZATION),
    (6216, Cloth::GRAVITY),
    (6217, Cloth::BENDING),
    (6218, Cloth::BENDING_ORTHO),
    (6219, Cloth::DAMPING),
    (6220, Cloth::COLLISION_TWO_WAY),
    (6221, Cloth::TRIANGLE_COLLISION),
    (6222, Cloth::TEARABLE),
    (6223, Cloth::HARDWARE),
    (6224, Cloth::COM_DAMPING),
];

/// Collision groups mask read by `ReadClothBlueprint` (0x005918A0) from `MMHShapeCollisionMask*` fields (without
/// `FADEABLE` / `NOT_FADEABLE`).
fn cloth_collision_mask(s: &gff4::Struct<'_>) -> u32 {
    const MASK_FIELDS: [(u32, u32); 9] = [
        (MASK_ITEMS, collision::ITEMS),
        (MASK_CREATURES, collision::CREATURES),
        (MASK_PLACEABLES, collision::PLACEABLES),
        (MASK_TRIGGERS, collision::TRIGGERS),
        (MASK_STATIC_GEOMETRY, collision::STATIC_GEOMETRY),
        (MASK_NONWALKABLE, collision::NONWALKABLE),
        (MASK_WALKABLE, collision::WALKABLE),
        (MASK_WATER, collision::WATER),
        (MASK_TERRAIN_WALL, collision::TERRAIN_WALL),
    ];
    let mut mask = if flag(s, MASK_ALL) { collision::ALL } else { 0 };
    for (field, bit) in MASK_FIELDS {
        if flag(s, field) {
            mask |= bit;
        }
    }
    if mask != 0 {
        mask |= collision::ANY;
    }
    mask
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
        flags: CLOTH_FLAG_MAP
            .into_iter()
            .filter(|&(field, _)| flag(s, field))
            .fold(0, |bits, (_, mask)| bits | mask),
        casts_runtime_shadow: flag(s, MESH_CAST_RUNTIME_SHADOW),
        collision_mask: cloth_collision_mask(s),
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

#[cfg(test)]
mod cloth_tests {
    use super::*;
    use crate::gff4::GENERIC;
    use crate::gff4::test_file::{GENERIC_REFS, Gff4, STRING, U8};
    use crate::model::reader::{MMH_NAME, MODEL_MESH_FILE, read};

    #[test]
    fn cloth_flags_match_physx_nx_cloth_flag_bits_with_0x400_gap() {
        assert_eq!(Cloth::COLLISION_TWO_WAY, 0x200);
        assert_eq!(Cloth::TRIANGLE_COLLISION, 0x800);
        assert_eq!(Cloth::TEARABLE, 0x1000);
        assert_eq!(Cloth::HARDWARE, 0x2000);
        assert_eq!(Cloth::COM_DAMPING, 0x4000);

        let mut g = Gff4::new(*b"MMH ", *b"V0.1");
        let root_t = g.template(
            *b"mdlh",
            &[(MODEL_MESH_FILE, STRING, 0), (CHILDREN, GENERIC, GENERIC_REFS)],
        );
        let cloth_t = g.template(
            *b"nclt",
            &[
                (MMH_NAME, STRING, 0),
                (MASK_ITEMS, U8, 0),
                (MASK_STATIC_GEOMETRY, U8, 0),
                (MESH_CAST_RUNTIME_SHADOW, U8, 0),
                (6220, U8, 0),
                (6221, U8, 0),
                (6222, U8, 0),
                (6223, U8, 0),
                (6224, U8, 0),
                (MASK_WALKABLE, U8, 0),
                (CHILDREN, GENERIC, GENERIC_REFS),
            ],
        );
        let root = g.add(root_t);
        g.string(root, MODEL_MESH_FILE, "banner.msh");
        let nclt = g.add(cloth_t);
        g.string(nclt, MMH_NAME, "banner");
        g.put(nclt, MASK_ITEMS, &[1]);
        g.put(nclt, MASK_STATIC_GEOMETRY, &[1]);
        g.put(nclt, MESH_CAST_RUNTIME_SHADOW, &[1]);
        for field in [6220, 6221, 6222, 6223, 6224] {
            g.put(nclt, field, &[1]);
        }
        g.put(nclt, MASK_WALKABLE, &[1]);
        g.generic_structs(nclt, CHILDREN, &[]);
        g.generic_structs(root, CHILDREN, &[nclt]);

        let h = read(&g.bytes()).expect("cloth model");
        let cloth = h.nodes[0].cloth.as_ref().expect("cloth");
        assert_eq!(cloth.flags, 0x200 | 0x800 | 0x1000 | 0x2000 | 0x4000);
        assert_eq!(cloth.flags & 0x400, 0);
        assert!(cloth.casts_runtime_shadow);
        assert_eq!(
            cloth.collision_mask,
            collision::ITEMS | collision::STATIC_GEOMETRY | collision::WALKABLE | collision::ANY
        );
    }
}
