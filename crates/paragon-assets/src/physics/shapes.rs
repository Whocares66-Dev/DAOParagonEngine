use paragon_formats::{collision, gff4};

/// A shape's kind (MMHShapeType).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeKind {
    Sphere,
    Box,
    Capsule,
    Other,
}

/// One shape of a model's .phy, in the frame of the node it hangs under. `position` and `rotation` are the local pose
/// the engine hands PhysX: the file's, and for a capsule its own frame inside it (a turn of -pi/2 about x and
/// radius + height / 2 up the file's z: CapsuleShapePrototype 0x005AF440, SetShapeRadius 0x005AF750, SetShapeHeight
/// 0x005AF7E0, composed by 0x0081B420; native/daolib_shim.cpp's `ShapeLocalPose`), so a capsule lies along its y as
/// PhysX 2.8's does, standing on the file's position along the file frame's +z.
#[derive(Clone, Debug, PartialEq)]
pub struct PhysicsShape {
    /// `MMHShapeName`: the shape's own name (e.g. `"Capsule02"`), matched by type-2 cloth attachments.
    pub name: String,
    /// The node it hangs under: "Chest1", "GOB".
    pub node: String,
    pub kind: ShapeKind,
    pub position: [f32; 3],
    /// x, y, z, w.
    pub rotation: [f32; 4],
    /// A box's half extents.
    pub dimensions: [f32; 3],
    pub radius: f32,
    /// A capsule's distance between its hemispheres' centres.
    pub height: f32,
    /// MMHShapeAllowEmitterSpawn.
    pub allow_emitter_spawn: bool,
    /// MMHShapeVolume: its weight among the shapes an emitter is born on.
    pub volume: f32,
    /// bits0, as the engine builds it from the MMHShapeCollisionMask* flags (0x00589DB0; DAOLib dev/COLLISION.md
    /// section 1): a creature's body capsules are Creatures | Nonwalkable (0x2 | 0x01000000).
    pub mask: u32,
}

/// `QuaternionOf`).
fn quaternion_of(r: &[f32; 9]) -> [f32; 4] {
    let trace = r[0] + r[4] + r[8];
    if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        [(r[7] - r[5]) / s, (r[2] - r[6]) / s, (r[3] - r[1]) / s, 0.25 * s]
    } else if r[0] > r[4] && r[0] > r[8] {
        let s = (1.0 + r[0] - r[4] - r[8]).sqrt() * 2.0;
        [0.25 * s, (r[1] + r[3]) / s, (r[2] + r[6]) / s, (r[7] - r[5]) / s]
    } else if r[4] > r[8] {
        let s = (1.0 + r[4] - r[0] - r[8]).sqrt() * 2.0;
        [(r[1] + r[3]) / s, 0.25 * s, (r[5] + r[7]) / s, (r[2] - r[6]) / s]
    } else {
        let s = (1.0 + r[8] - r[0] - r[4]).sqrt() * 2.0;
        [(r[2] + r[6]) / s, (r[5] + r[7]) / s, 0.25 * s, (r[3] - r[1]) / s]
    }
}

/// `ReadPHYShape` (0x00589DB0), the end of it: one shape as `paragon_formats::collision::shapes_of` read it from its
/// `shap` struct, added to its collision object or cancelled. A type from 1 to 5 ends in the builder's slot 0x74
/// (`PHYToBlueprintBuilder::AddShape` 0x005AEE20), any other (`Kind::Unknown`) in its slot 0x78 (0x0058A4DE-0x0058A4E5,
/// `CancelShape` 0x005AEE40), which leaves the object without the shape: `None`. A convex (4) and a mesh (5) are kept
/// as [`ShapeKind::Other`].
fn read_phy_shape(shape: collision::Shape) -> Option<PhysicsShape> {
    let kind = match shape.kind {
        collision::Kind::Sphere => ShapeKind::Sphere,
        collision::Kind::Box => ShapeKind::Box,
        collision::Kind::Capsule => ShapeKind::Capsule,
        collision::Kind::Convex | collision::Kind::Mesh => ShapeKind::Other,
        collision::Kind::Unknown => return None,
    };
    let local = collision::local_pose_of(&shape);
    Some(PhysicsShape {
        name: shape.name,
        node: shape.node,
        kind,
        position: local.translation,
        rotation: quaternion_of(&local.rotation),
        dimensions: shape.dimensions,
        radius: shape.radius,
        height: shape.height,
        allow_emitter_spawn: shape.allow_emitter_spawn,
        volume: shape.volume,
        mask: shape.mask,
    })
}

/// The shapes of a .phy's bytes, in the file's order, each as [`read_phy_shape`] keeps it; none for bytes that are
/// no .phy.
pub fn physics_shapes(phy: &[u8]) -> Vec<PhysicsShape> {
    read_shapes(phy).into_iter().filter_map(read_phy_shape).collect()
}

pub(super) fn read_shapes(phy: &[u8]) -> Vec<collision::Shape> {
    gff4::File::parse(phy).map_or_else(|_| Vec::new(), |file| collision::shapes_of(&file))
}
