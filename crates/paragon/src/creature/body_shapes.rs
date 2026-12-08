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
    /// The creature's body capsules as the cursor's ray meets them (mask 2, following their bones: kinematic actors of
    /// `MMHNodeCollisionObjType` 1, DAOLib dev/GUI.md "Creatures in the cursor's mask"): each a segment between its
    /// hemispheres' centres in the world's space, with its radius. A sphere is a segment of no length; a box is not
    /// met.
    pub fn capsules(&self, globals: &Query<&GlobalTransform>) -> Vec<(Vec3, Vec3, f32)> {
        self.0
            .iter()
            .filter_map(|(node, local, shape)| {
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
            .collect()
    }
}
