//! Cloth bounds and the camera and visibility tests that control simulation.

use paragon_math::math::Vec3;

/// A cloth farther than this from the camera (centre to eye, squared; 0x00BF87B0 is 10000.0) is made static.
pub const RUN_DISTANCE_SQUARED: f32 = 10000.0;

/// `PhysicsCloth::GetBoundingSphere`'s halving of the bounds' min + max for the centre: the double at 0x00AE70F8
/// (read at 0x008307FC).
const BOUNDS_HALF: f32 = 0.5;

/// `PhysicsCloth::GetBoundingSphere`'s centre (0x00830780): the middle of the vertices' box, its least and greatest
/// corners summed and halved (the double 0.5 at 0x00AE70F8, read at 0x008307FC), not the vertices' mean.
pub fn bounding_sphere_centre(low: Vec3, high: Vec3) -> Vec3 {
    (low + high) * BOUNDS_HALF
}

/// `PhysicsCloth::GetBoundingSphere`'s radius (0x00830780): the length of the vertices' box's half extents
/// (`NxBounds3::getExtents`, then `NxVec3::magnitude`), so the sphere holds the whole box. The frustum culler tests
/// this sphere at [`bounding_sphere_centre`] for the cloth's view gate ([`cloth_runs`]).
pub fn bounding_sphere_radius(low: Vec3, high: Vec3) -> f32 {
    ((high - low) * BOUNDS_HALF).length()
}

/// The run gate's distance test (0x00563A1A-0x00563A73): the camera less the sphere's centre, `(y^2 + x^2) + z^2` on
/// the x87 and stored as a float, is near unless it is greater than [`RUN_DISTANCE_SQUARED`] (`TEST AH, 0x41` takes
/// less, equal and unordered alike), so a NaN is near.
pub fn is_near(apart: Vec3) -> bool {
    let [x, y, z] = apart.to_array().map(f64::from);
    let squared = ((y * y + x * x) + z * z) as f32;
    squared.partial_cmp(&RUN_DISTANCE_SQUARED) != Some(std::cmp::Ordering::Greater)
}

/// Whether a cloth steps this frame (`ObjectNodeCloth::Update` 0x00563950): only while its simulation is on (the node's
/// +0x447, read at 0x00563AC3; on from its constructor 0x00564EB0, at 0x00564FF3, and switched by `EnableSimulation`
/// 0x00563570 and `DisableSimulation` 0x00563590), and then only while its object is shown and the camera is not far
/// (0x00563B6A-0x00563B93). A cloth whose simulation is off leaves its update there, its wind not advanced, and keeps
/// its pose; the far flag is measured before that test either way (0x00563A63, 0x00563A6C).
///
/// `in_view` is the frustum culler's gate (`simulateGate`, set in the constructor): the scene's culler
/// (`Renderer::IGenericMeshFrustumCuller::TestNode` 0x00A24930, a cloth being a node of kind 10) tests the cloth's
/// bounding sphere ([`bounding_sphere_centre`], [`bounding_sphere_radius`]) against the camera's frustum each time it
/// is asked of the node, clears the gate where the sphere is outside and sets it where it is not. A cloth out of view
/// is therefore made static where it is, its wind not advanced, and wakes when it is seen again; one the culler has not
/// been asked of keeps the gate as it stands. The shadow casters' culler has a `TestNode` of its own
/// (`CShadowCasterCuller::TestNode`), which answers true for a cloth without touching the gate, so only the view's
/// frustum decides it.
pub fn cloth_runs(simulating: bool, shown: bool, in_view: bool, far: bool) -> bool {
    simulating && shown && in_view && !far
}

#[cfg(test)]
mod tests;
