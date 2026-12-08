//! What the game decides for a cloth besides its wind's value and its run gate ([`crate::physics::cloth_wind`]): the
//! acceleration it hands PhysX each update, and what its file's attachments hold (`ObjectNodeCloth::Update` 0x00563950,
//! `PhysicsCloth::AttachToShapes` 0x008304F0).

use paragon_math::math::Vec3;

/// The cloth's external acceleration (`NxCloth::setExternalAcceleration`, which PhysX 2.8 adds to every particle that
/// is not attached, as it adds gravity: one vector for the whole cloth).
///
/// The cloth is made with its file's (`PhysicsCloth::CreateNxCloth` 0x008308B0, `MMHClothExternalAcceleration`). Each
/// update that runs the wind then sets the wind's vector over it, component by component: `SetClothParameter`
/// 0x0082C860 three times with parameters 12, 13 and 14 (0x00563CBA, 0x00563CD6, 0x00563CF2), each of which reads the
/// cloth's vector, writes one component and sets it back (`PhysicsNxClothVariableSet<float>::Apply`). So once the wind
/// has run, `wind` given, the file's is gone and the acceleration is the wind's alone; before it, the file's.
///
/// The wind runs at every update of a cloth that steps and has vertices: a description is made with its wind enabled
/// (`ClothDescription::SetDefaults`, +0x78 = 1) and no file field changes that, and the wind's space (+0x7C) is made 0,
/// so the vector is never turned by the object's orientation (the test of 1 at 0x00563C65). A level with no wind hands
/// the zero vector, which replaces the file's just the same.
pub fn external_acceleration(file: Vec3, wind: Option<Vec3>) -> Vec3 {
    wind.unwrap_or(file)
}

/// `MMHClothAttachmentType` 1: the cloth is attached to every shape of every actor of its object
/// (`NxCloth::attachToShape`, 0x00830581-0x008306A3), which holds the vertices that lie inside a shape.
pub const ATTACH_TO_OBJECT: u32 = 1;

/// `MMHClothAttachmentType` 2: the cloth is attached to the object's shape of the entry's name (0x008306FC).
pub const ATTACH_TO_SHAPE: u32 = 2;

/// `MMHClothAttachmentType` 3: one vertex, the entry's `MMHClothAttachmentVertexID`, is attached to the named shape at
/// the entry's local position (`NxCloth::attachVertexToShape`, 0x00830713 on).
pub const ATTACH_VERTEX: u32 = 3;

/// One entry of a cloth's attachment list (`ModelHierarchyReader::ReadClothAttachment` 0x0058F3E0), as far as the
/// install's reader hands it over: the type and the vertex. Left: the shape's name and the local position (types 2 and
/// 3) and the tearable flag, which DAOLib's `model::ClothAttachment` holds and Paragon's shim does not pass on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attachment {
    pub kind: u32,
    /// The vertex's index, none for the file's null.
    pub vertex: Option<u32>,
}

/// What a cloth's attachments hold, [`held`]'s answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Held {
    /// Whether an entry attaches the cloth to shapes of its object (types 1 and 2): the vertices inside them are held,
    /// which only the host's shapes can say.
    pub by_shapes: bool,
    /// The vertices held by their index (type 3), each once, in the list's order.
    pub vertices: Vec<usize>,
}

/// `PhysicsCloth::AttachToShapes` (0x008304F0) over a cloth's attachment list: what holds a cloth of `vertex_count`
/// vertices is what its file lists, and nothing else. A cloth with no attachment is held nowhere.
///
/// Left: an entry of type 2 or 3 whose named shape the object lacks ends the walk, the entries after it unread
/// (`FindShapeByName` 0x008391A0 answering none, the return at 0x008306FA); the names are not handed over (see
/// [`Attachment`]), so every such shape is taken as found. A type-3 vertex is pinned at its local position in the
/// shape's frame; the host, with no position, holds it where it rests. An index at or past the count is dropped here,
/// where the exe hands it to PhysX as it is.
pub fn held(attachments: &[Attachment], vertex_count: usize) -> Held {
    let mut held = Held::default();
    for attachment in attachments {
        match attachment.kind {
            ATTACH_TO_OBJECT | ATTACH_TO_SHAPE => held.by_shapes = true,
            ATTACH_VERTEX => {
                if let Some(vertex) = attachment.vertex.map(|v| v as usize)
                    && vertex < vertex_count
                    && !held.vertices.contains(&vertex)
                {
                    held.vertices.push(vertex);
                }
            }
            _ => {}
        }
    }
    held
}

#[cfg(test)]
mod tests {
    use super::*;

    /// When a cloth's wind has run, the cloth's external acceleration shall be the wind's vector alone, the file's
    /// replaced even by a wind of zero; before the wind has run it shall be the file's. [ObjectNodeCloth::Update
    /// 0x00563950: 0x00563CBA, 0x00563CD6, 0x00563CF2; CreateNxCloth 0x008308B0]
    #[test]
    fn a_cloths_wind_replaces_its_files_external_acceleration() {
        let file = Vec3::new(0.0, 0.0, 3.0);
        let wind = Vec3::new(-1.75, -0.96, 0.0);
        assert_eq!(external_acceleration(file, Some(wind)), wind);
        assert_eq!(external_acceleration(file, Some(Vec3::ZERO)), Vec3::ZERO);
        assert_eq!(external_acceleration(file, None), file);
    }

    /// Where a cloth's attachment list has entries of type 3, the cloth shall be held at those vertices by their
    /// index; where it has an entry of type 1 or 2 it shall be held by its object's shapes; a cloth with no attachment
    /// shall be held nowhere. [PhysicsCloth::AttachToShapes 0x008304F0; ReadClothAttachment 0x0058F3E0]
    #[test]
    fn a_cloth_is_held_where_its_attachments_say() {
        let vertex = |v| Attachment {
            kind: ATTACH_VERTEX,
            vertex: Some(v),
        };
        // A flag held along its pole's edge: the vertices listed, not its top row.
        let flag = held(&[vertex(0), vertex(4), vertex(8)], 16);
        assert!(!flag.by_shapes);
        assert_eq!(flag.vertices, vec![0, 4, 8]);
        // The banners' one entry: the object's shapes, no vertex of its own.
        let banner = held(
            &[Attachment {
                kind: ATTACH_TO_OBJECT,
                vertex: None,
            }],
            16,
        );
        assert!(banner.by_shapes);
        assert!(banner.vertices.is_empty());
        assert_eq!(held(&[], 16), Held::default());
    }
}
