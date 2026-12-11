//! A creature's body shapes: its parts' physics shapes under the Creatures mask, bound to the nodes of its figure. The
//! camera's near fade tests the sphere about the camera against them (camera/near_fade.rs), and the cursor's ray meets
//! their capsules (input/controls.rs).

use bevy::math::Affine3A;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_assets::{PhysicsShape, ShapeKind};
use std::borrow::Cow;
use std::sync::Arc;

fn lowercase_ascii(text: &str) -> Cow<'_, str> {
    if text.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Owned(text.to_ascii_lowercase())
    } else {
        Cow::Borrowed(text)
    }
}

/// The mask the Creatures flag of a .phy shape sets (DAOLib dev/COLLISION.md section 1).
pub(crate) const BODY_MASK: u32 = 0x2;

/// A creature's body shapes (its parts' .phy shapes under mask 2) bound to its nodes: a component of its figure
/// (figure.rs), whose nodes they are.
#[derive(Component)]
pub struct BodyShapes(pub(crate) Vec<(Entity, Affine3A, PhysicsShape)>);

/// The shapes of a creature's parts under mask 2, bound to its nodes as the vfx's are (render/vfx/start.rs
/// `bind_shapes`: a later part's shapes under a bone take the place of an earlier part's).
pub(crate) fn body_shapes(
    install: &paragon_assets::Index,
    read: &mut HashMap<String, Arc<Vec<PhysicsShape>>>,
    owner: Entity,
    children: &Query<&Children>,
    parts: &Query<&crate::creature::model_parts::PhysicsPart>,
    names: &Query<&Name>,
) -> Option<Vec<(Entity, Affine3A, PhysicsShape)>> {
    let mut found: Vec<&crate::creature::model_parts::PhysicsPart> = children
        .iter_descendants(owner)
        .filter_map(|e| parts.get(e).ok())
        .filter(|p| !p.item)
        .collect();
    if found.is_empty() {
        return None;
    }
    found.sort_by_key(|p| p.order);
    let mut by_node: HashMap<String, Vec<(Entity, Affine3A, PhysicsShape)>> = HashMap::new();
    let mut nodes: HashMap<String, Entity> = HashMap::new();
    let mut own: HashMap<String, Vec<(Entity, Affine3A, PhysicsShape)>> = HashMap::new();
    for part in found {
        let model = lowercase_ascii(&part.model);
        let shapes: &[PhysicsShape] = if let Some(cached) = read.get(model.as_ref()) {
            cached
        } else {
            let loaded = Arc::new(
                install
                    .read(&format!("{model}.phy"))
                    .map_or_default(|b| paragon_assets::physics_shapes(&b)),
            );
            read.entry(model.into_owned()).or_insert(loaded)
        };
        if shapes.is_empty() {
            continue;
        }
        nodes.clear();
        for e in children.iter_descendants(part.scope) {
            if let Ok(name) = names.get(e) {
                let key = lowercase_ascii(name.as_str());
                if !nodes.contains_key(key.as_ref()) {
                    nodes.insert(key.into_owned(), e);
                }
            }
        }
        own.clear();
        for shape in shapes {
            let key = lowercase_ascii(&shape.node);
            let Some(&node) = nodes.get(key.as_ref()) else { continue };
            let list = if let Some(existing) = own.get_mut(key.as_ref()) {
                existing
            } else {
                own.entry(key.into_owned()).or_default()
            };
            if shape.mask & BODY_MASK != 0 && shape.kind != ShapeKind::Other {
                let q = shape.rotation;
                let local = Affine3A::from_rotation_translation(
                    Quat::from_xyzw(q[0], q[1], q[2], q[3]).normalize(),
                    Vec3::from_array(shape.position),
                );
                list.push((node, local, shape.clone()));
            }
        }
        by_node.extend(own.drain());
    }
    Some(by_node.into_values().flatten().collect())
}

impl BodyShapes {
    /// Zero-allocation iterator over the creature's body capsules in world space (mask 2, following their bones:
    /// kinematic actors of `MMHNodeCollisionObjType` 1, DAOLib dev/GUI.md "Creatures in the cursor's mask"): each a
    /// segment between its hemispheres' centres in the world's space, with its radius. A sphere is a segment of no
    /// length; a box is not met.
    pub fn capsules_iter<'a>(
        &'a self,
        globals: &'a Query<&GlobalTransform>,
    ) -> impl Iterator<Item = (Vec3, Vec3, f32)> + 'a {
        self.0.iter().filter_map(|(node, local, shape)| {
            let at = globals.get(*node).ok()?.affine() * *local;
            let radius = shape.radius * at.matrix3.y_axis.length();
            match shape.kind {
                ShapeKind::Capsule => Some((
                    at.transform_point3(Vec3::new(0.0, -shape.height * 0.5, 0.0)),
                    at.transform_point3(Vec3::new(0.0, shape.height * 0.5, 0.0)),
                    radius,
                )),
                ShapeKind::Sphere => {
                    let c = Vec3::from(at.translation);
                    Some((c, c, radius))
                }
                _ => None,
            }
        })
    }

    /// Collects [`Self::capsules_iter`] into a `Vec`.
    pub fn capsules(&self, globals: &Query<&GlobalTransform>) -> Vec<(Vec3, Vec3, f32)> {
        self.capsules_iter(globals).collect()
    }
}

/// Squared Euclidean distance from `point` to the closed line segment `[a, b]`.
#[inline]
pub(crate) fn point_segment_dist_sq(point: Vec3, a: Vec3, b: Vec3) -> f32 {
    let ab = b - a;
    let ab_len_sq = ab.length_squared();
    if ab_len_sq <= 1e-12 {
        return point.distance_squared(a);
    }
    let t = ((point - a).dot(ab) / ab_len_sq).clamp(0.0, 1.0);
    point.distance_squared(a + ab * t)
}

/// Conservative ray-vs-bounding-sphere pre-filter (unit `direction`, non-negative `reach`).
#[inline]
pub(crate) fn ray_hits_sphere(origin: Vec3, direction: Vec3, reach: f32, center: Vec3, radius: f32) -> bool {
    let m = origin - center;
    let c = m.length_squared() - radius * radius;
    if c <= 0.0 {
        return true;
    }
    let b = m.dot(direction);
    if b > 0.0 {
        return false;
    }
    let discr = b * b - c;
    if discr < 0.0 {
        return false;
    }
    (-b - discr.sqrt()) <= reach
}

#[inline]
fn ray_sphere_entry(origin: Vec3, unit_dir: Vec3, center: Vec3, radius: f32) -> Option<f32> {
    let m = origin - center;
    let c = m.length_squared() - radius * radius;
    if c <= 0.0 {
        return Some(0.0);
    }
    let b = m.dot(unit_dir);
    if b > 0.0 {
        return None;
    }
    let discr = b * b - c;
    if discr < 0.0 {
        return None;
    }
    Some((-b - discr.sqrt()).max(0.0))
}

/// Analytic first surface-entry distance (in metres, in `0.0..=reach`) of a ray `(origin, direction)` against the
/// capsule with segment `[a, b]` and `radius`. `direction` need not be unit length. Returns `Some(0.0)` when `origin`
/// starts inside or on the capsule (even for zero-length probes with `reach == 0.0`), and `None` for non-finite inputs
/// or non-positive radii.
pub(crate) fn ray_capsule(origin: Vec3, direction: Vec3, reach: f32, a: Vec3, b: Vec3, radius: f32) -> Option<f32> {
    if !origin.is_finite()
        || !direction.is_finite()
        || !a.is_finite()
        || !b.is_finite()
        || !reach.is_finite()
        || !radius.is_finite()
        || reach < 0.0
        || radius <= 0.0
    {
        return None;
    }
    if point_segment_dist_sq(origin, a, b) <= radius * radius {
        return Some(0.0);
    }
    let dir_len_sq = direction.length_squared();
    if reach <= 0.0 || dir_len_sq <= 1e-12 {
        return None;
    }
    let d = direction / dir_len_sq.sqrt();
    let ab = b - a;
    let ab_len_sq = ab.length_squared();
    if ab_len_sq <= 1e-12 {
        return ray_sphere_entry(origin, d, a, radius).filter(|&t| t <= reach);
    }
    let mut best: Option<f32> = None;
    let mut consider = |t: f32| {
        if t <= reach {
            best = Some(best.map_or(t, |cur| cur.min(t)));
        }
    };
    if let Some(t) = ray_sphere_entry(origin, d, a, radius) {
        consider(t);
    }
    if let Some(t) = ray_sphere_entry(origin, d, b, radius) {
        consider(t);
    }
    // Infinite cylinder wall around axis `u`, clamped to the finite segment `[a, b]`.
    let u = ab / ab_len_sq.sqrt();
    let ao = origin - a;
    let d_perp = d - u * d.dot(u);
    let m_perp = ao - u * ao.dot(u);
    let qa = d_perp.length_squared();
    if qa > 1e-12 {
        let qb = m_perp.dot(d_perp);
        let qc = m_perp.length_squared() - radius * radius;
        let discr = qb * qb - qa * qc;
        if discr >= 0.0 {
            let t_cyl = (-qb - discr.sqrt()) / qa;
            if t_cyl >= 0.0 && t_cyl <= reach {
                let h = (ao + d * t_cyl).dot(ab);
                if h >= 0.0 && h <= ab_len_sq {
                    consider(t_cyl);
                }
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analytic_ray_capsule_handles_all_axes_spheres_inside_and_invalid_inputs() {
        for axis in 0..3 {
            let a = [2.0f32, 3.0, 4.0];
            let mut b = a;
            b[axis] += 2.0;
            let mut o = a;
            o[axis] -= 3.0;
            let mut dir = [0.0f32; 3];
            dir[axis] = 2.0;
            let entry = ray_capsule(
                Vec3::from_array(o),
                Vec3::from_array(dir),
                5.0,
                Vec3::from_array(a),
                Vec3::from_array(b),
                0.4,
            )
            .unwrap();
            assert!((entry - 2.6).abs() < 1e-4, "axis {axis}: {entry}");
            assert!(
                ray_capsule(
                    Vec3::from_array(o),
                    Vec3::from_array(dir),
                    2.5,
                    Vec3::from_array(a),
                    Vec3::from_array(b),
                    0.4,
                )
                .is_none()
            );
            assert!(
                ray_capsule(
                    Vec3::from_array(o),
                    -Vec3::from_array(dir),
                    5.0,
                    Vec3::from_array(a),
                    Vec3::from_array(b),
                    0.4,
                )
                .is_none()
            );
        }
        // Zero-length capsule matches sphere and point-inside returns 0 even with zero direction/reach.
        let c = Vec3::new(4.0, 2.0, 1.0);
        assert_eq!(ray_capsule(c, Vec3::ZERO, 0.0, c, c, 0.5), Some(0.0));
        assert!(ray_capsule(Vec3::new(6.0, 2.0, 1.0), Vec3::ZERO, 0.0, c, c, 0.5).is_none());
        let entry = ray_capsule(Vec3::new(0.0, 2.0, 1.0), Vec3::X, 10.0, c, c, 0.5).unwrap();
        assert!((entry - 3.5).abs() < 1e-4);
        // Invalid inputs rejected.
        assert!(ray_capsule(Vec3::splat(f32::NAN), Vec3::X, 10.0, Vec3::ZERO, Vec3::Y, 0.4).is_none());
        assert!(ray_capsule(Vec3::ONE, Vec3::X, f32::INFINITY, Vec3::ZERO, Vec3::Y, 0.4).is_none());
        assert!(ray_capsule(Vec3::ONE, Vec3::X, 10.0, Vec3::ZERO, Vec3::Y, -0.4).is_none());
    }
}
