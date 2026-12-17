//! Public value types returned and accepted by [`super::Collision`].

use super::sys;

/// Where a ray met a shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub point: [f32; 3],
    /// Metres from the ray's start.
    pub distance: f32,
    /// The mask of the shape met.
    pub bits0: u32,
    /// The placeable met (`Collision::add_prop`'s id); none for the level.
    pub prop: Option<u32>,
    /// The room id of the level's actor met (its record's EnvRoomID); none for no record and for placeables.
    pub room: Option<i32>,
    /// The unit normal of the surface met as the SDK reports it (`worldNormal`, copied unchanged by
    /// `RaycastClosestSegment` 0x0082DEB0 and `RaycastReportAll::onHit` 0x00828400): a triangle's by its winding.
    pub normal: [f32; 3],
    /// The surface's sound (a `sound_geometry_mat_types` row): the fourth word of the level's actor record met, which
    /// the engine reads at 0x0081C4F0 for a ray's hit (DAOLib dev/COLLISION.md's actor record); 0 for no record. A
    /// placeable's shape gives its model's sound material instead (the first top node's `MMHNodeSoundMaterial`, 6330,
    /// which the exe caches at Object +0x2F0 by 0x00543E70; that the first top is the node is inferred, 0 with none).
    pub sound: i32,
    /// The ray report's edge angle in degrees (`RaycastReportAll::onHit` 0x00828400, record +0x30): how closely the ray
    /// passes a sphere's, box's (at most 45) or capsule's edge, seen from its start; 0 for any other shape.
    pub edge_angle: f32,
}

impl From<sys::DlCollisionHit> for Hit {
    fn from(h: sys::DlCollisionHit) -> Self {
        Self {
            point: h.point,
            distance: h.distance,
            bits0: h.bits0,
            prop: u32::try_from(h.prop).ok(),
            room: (h.room != -1).then_some(h.room),
            normal: h.normal,
            sound: h.sound,
            edge_angle: h.edge_angle,
        }
    }
}

/// Where a swept capsule first touched something ([`super::Collision::sweep_first`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SweepHit {
    /// Along the motion: 0 at its start, 1 at its end.
    pub t: f32,
    /// The touch, on the surface touched.
    pub point: [f32; 3],
    /// Unit, out of the surface toward the capsule.
    pub normal: [f32; 3],
    /// The shape's mask; 0 for another capsule.
    pub bits0: u32,
    /// Which of the other capsules was touched; none for a shape of the scene.
    pub other: Option<usize>,
    /// The capsule touched it at its start (`t` is 0).
    pub starts_inside: bool,
}

/// A SpeedTree collision object as the DLL gives it (`CSpeedTreeRT::GetCollisionObject`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TreeObject {
    /// 0 sphere, 1 capsule, 2 box.
    pub kind: i32,
    pub position: [f32; 3],
    /// A sphere's radius; a capsule's radius and height; a box's three.
    pub dimensions: [f32; 3],
    /// Degrees.
    pub angles: [f32; 3],
}

/// One tree instance's collision: its objects, place, heading about z (radians) and scale.
#[derive(Clone, Debug)]
pub struct TreeActor {
    pub objects: std::sync::Arc<Vec<TreeObject>>,
    pub at: [f32; 3],
    pub yaw: f32,
    pub scale: f32,
}

/// Parameters for the SDK capsule controller, in z-up world metres.
#[derive(Clone, Copy, Debug)]
pub struct ControllerMove {
    pub centre: [f32; 3],
    pub radius: f32,
    pub height: f32,
    pub motion: [f32; 3],
    pub step_offset: f32,
    pub contact_offset: f32,
    pub slope_limit: f32,
    pub min_distance: f32,
    pub elapsed: f32,
    pub mask: u32,
}

/// SDK controller centre and collision flags (sides=1, up=2, down=4).
#[derive(Clone, Copy, Debug)]
pub struct ControllerMoved {
    pub centre: [f32; 3],
    pub flags: u32,
}
