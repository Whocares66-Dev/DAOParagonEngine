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
/// install's reader hands it over: the type, the vertex and the named shape. Left: the local position (type 3) and the
/// tearable flag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attachment {
    pub kind: u32,
    /// The vertex's index, none for the file's null.
    pub vertex: Option<u32>,
    /// The shape's name (types 2 and 3).
    pub shape: String,
}

/// `PhysicsCloth::AttachToShapes` (0x008304F0): the vertices of a cloth of `vertex_count` vertices its attachment
/// list holds, walked in the file's order. Type 1 holds the vertices inside any of the object's shapes; any other type
/// first finds its named shape (`FindShapeByName` 0x008391A0, `find`, the shape's index), and where the object has none
/// the walk ends there, the entries after it unread (the return at 0x008306FA), as it does at a type other than 1, 2
/// or 3, whose name `ReadClothAttachment` (0x0058F3E0) never reads and whose empty name `FindShapeByName` (0x0081EBB0)
/// never finds; type 2 then holds the vertices inside
/// that shape (`NxCloth::attachToShape` 0x008306FC), type 3 its one vertex (`attachVertexToShape`, 0x00830713 on).
/// `inside(shape, vertex)` answers whether the vertex at rest lies in the shape (none: in any of the object's). Each
/// vertex is held once, in the order held; a cloth with no attachment is held nowhere.
///
/// Not ported: a type-3 vertex is pinned at its local position in the shape's frame; the host, with no position, holds
/// it where it rests. An index at or past the count is dropped here, where the exe hands it to PhysX as it is.
pub fn held(
    attachments: &[Attachment],
    vertex_count: usize,
    find: &dyn Fn(&str) -> Option<usize>,
    inside: &dyn Fn(Option<usize>, usize) -> bool,
) -> Vec<usize> {
    let mut held = Vec::new();
    let mut hold = |vertex: usize| {
        if vertex < vertex_count && !held.contains(&vertex) {
            held.push(vertex);
        }
    };
    for attachment in attachments {
        let shape = match attachment.kind {
            ATTACH_TO_OBJECT => None,
            ATTACH_TO_SHAPE | ATTACH_VERTEX => match find(&attachment.shape) {
                Some(shape) => Some(shape),
                None => break,
            },
            _ => break,
        };
        match (attachment.kind, attachment.vertex) {
            (ATTACH_VERTEX, Some(vertex)) => hold(vertex as usize),
            (ATTACH_VERTEX, None) => {}
            _ => (0..vertex_count).filter(|&v| inside(shape, v)).for_each(&mut hold),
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
    /// index; where it has an entry of type 1 or 2 it shall be held by the vertices inside its object's shapes; a cloth
    /// with no attachment shall be held nowhere. [PhysicsCloth::AttachToShapes 0x008304F0]
    #[test]
    fn a_cloth_is_held_where_its_attachments_say() {
        let entry = |kind, vertex: Option<u32>| Attachment {
            kind,
            vertex,
            shape: "pole".into(),
        };
        let found = |name: &str| (name == "pole").then_some(0);
        let top = |_: Option<usize>, v: usize| v < 4;
        let flag = [0, 4, 8].map(|v| entry(ATTACH_VERTEX, Some(v)));
        assert_eq!(held(&flag, 16, &found, &top), vec![0, 4, 8]);
        assert_eq!(
            held(&[entry(ATTACH_TO_OBJECT, None)], 16, &found, &top),
            vec![0, 1, 2, 3]
        );
        assert!(held(&[], 16, &found, &top).is_empty());
    }
}
