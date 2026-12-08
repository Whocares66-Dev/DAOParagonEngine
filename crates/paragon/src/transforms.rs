//! A drawn node's world transform as the exe reads it: brought up to date first, or as last updated.
//!
//! The exe keeps each node's world matrix and brings it up to date lazily: `Object::UpdateTransforms` (0x00548ED0)
//! remakes an object's matrices when its place or a dependency changed, called each frame by the scene's update and on
//! demand by the reads that come first to it, `ObjectNode::EnsureTransformsUpdated` (0x0055DB50),
//! `UpdateAndGetWorldTranslation` (0x0055DE20), `UpdateAndGetWorldRotation` (0x0055DB10), `GetWorldMatrix`
//! (0x0055DFB0), and the game's own that call the first, `CCCreature::HeadTransform` (0x006A1EF0) and
//! `CCCreature::GetHeight` (0x006A1A30). Other reads take the matrix as the last update left it: `GetWorldTranslation`
//! (0x0055DDF0), `GetWorldRotation` (0x0055DAE0), an object's `GetPlace` (0x0054F6F0).
//!
//! Bevy makes `GlobalTransform` once a frame, in PostUpdate's `TransformSystems::Propagate`. Read before it, a node
//! gives last frame's place, which is the exe's "as last updated" for a node drawn before; but a node spawned or
//! reparented since has never been propagated and gives the origin (#520: the creation stage's camera on the floor). A
//! read the exe makes up to date is [`world_transform`] here, made from the local transforms of the node and its
//! ancestors (Bevy's [`TransformHelper`]); a system that has no need to run before the propagation runs after it and
//! reads the `GlobalTransform`; a read the exe makes as last updated keeps the `GlobalTransform`.

use bevy::prelude::*;
use bevy::transform::helper::TransformHelper;

/// The world transform of `node`, brought up to date as the exe's up-to-date reads bring it (the module's head): made
/// from the `Transform`s of the node and its ancestors as they stand now, whether or not the frame's propagation has
/// run since they were spawned, reparented or moved. None where the node or an ancestor has no `Transform`.
pub(crate) fn world_transform(transforms: &TransformHelper, node: Entity) -> Option<GlobalTransform> {
    transforms.compute_global_transform(node).ok()
}

/// The first of `figure`'s descendants named `name`, in any case (`ObjectNode::FindNodeByName` 0x0055E280 compares with
/// `EqualsNoCase` going down the children).
pub(crate) fn node_named(
    figure: Entity,
    name: &str,
    children: &Query<&Children>,
    names: &Query<&Name>,
) -> Option<Entity> {
    let matches = |&node: &Entity| names.get(node).is_ok_and(|n| n.as_str().eq_ignore_ascii_case(name));
    let mut parent = figure;
    while let Ok(nodes) = children.get(parent) {
        // Each single-child level has just one candidate. A branch needs the breadth-first iterator.
        let [node] = &**nodes else {
            return children.iter_descendants(parent).find(matches);
        };
        if matches(node) {
            return Some(*node);
        }
        parent = *node;
    }
    None
}

/// `CCCreature::HeadTransform` (0x006A1EF0): the world place of the figure's node named `head`, in Bevy's space, none
/// where the figure has no such node yet. The exe brings the node's transforms up to date before it reads the place
/// (`EnsureTransformsUpdated`, then `GetWorldTranslation`), as `CCCreature::GetHeight` (0x006A1A30) does for the head's
/// height, so a creature made or posed that frame gives its head where it stands ([`world_transform`]). Its callers run
/// before the frame's propagation: the creation stage's camera (ui/stage.rs), the portraits' studio (`PlaceCamera`
/// 0x007F3130, ui/portrait.rs), the explore camera's target height (camera/explore.rs) and the head's height the
/// script world is given (scripting/performer/places.rs).
pub(crate) fn head_transform(
    figure: Entity,
    children: &Query<&Children>,
    names: &Query<&Name>,
    transforms: &TransformHelper,
) -> Option<Vec3> {
    let head = node_named(figure, "head", children, names)?;
    Some(world_transform(transforms, head)?.translation())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use std::f32::consts::FRAC_PI_2;

    /// Fixture: where the figure stands in the game's frame, and the head node's height over the figure's place,
    /// metres, as two nodes give it (the morph's face is at 1.5 to 1.8 m).
    const MARK: Vec3 = Vec3::new(12.0, -7.0, 3.0);
    const NECK: f32 = 1.5;
    const HEAD_OVER_NECK: f32 = 0.2;

    /// A figure drawn this frame under a level's root (turned as every level's is: the game's z up under Bevy's y up):
    /// the root, the figure, its neck and its head (named `Head`, to find it in any case).
    fn figure_drawn_this_frame(world: &mut World) -> (Entity, Entity) {
        let root = world
            .spawn(Transform::from_rotation(Quat::from_rotation_x(-FRAC_PI_2)))
            .id();
        let figure = world.spawn((Transform::from_translation(MARK), ChildOf(root))).id();
        let neck = world
            .spawn((Name::new("neck"), Transform::from_xyz(0.0, 0.0, NECK), ChildOf(figure)))
            .id();
        let head = world
            .spawn((
                Name::new("Head"),
                Transform::from_xyz(0.0, 0.0, HEAD_OVER_NECK),
                ChildOf(neck),
            ))
            .id();
        (figure, head)
    }

    /// `CCCreature::HeadTransform` (0x006A1EF0) brings the head node's transforms up to date before it reads its world
    /// place, so the head of a figure drawn this frame, its nodes' `GlobalTransform`s not yet propagated, is at the
    /// figure's mark raised by the head's height in the game's frame, not at the origin.
    #[test]
    fn the_head_of_a_figure_drawn_this_frame_is_where_it_stands() {
        let mut world = World::new();
        let (figure, head) = figure_drawn_this_frame(&mut world);
        // Nothing has propagated: the head's GlobalTransform is still at the origin.
        assert_eq!(world.get::<GlobalTransform>(head).unwrap().translation(), Vec3::ZERO);
        let place = world
            .run_system_once(
                move |children: Query<&Children>, names: Query<&Name>, transforms: TransformHelper| {
                    crate::coords::to_game(head_transform(figure, &children, &names, &transforms).unwrap())
                },
            )
            .unwrap();
        let expected = MARK + Vec3::new(0.0, 0.0, NECK + HEAD_OVER_NECK);
        assert!(place.distance(expected) < 1e-4, "{place:?} against {expected}");
    }

    /// `CCCreature::HeadTransform` (0x006A1EF0) answers false where the model has no node named `head`: a figure whose
    /// nodes are not drawn yet gives no head.
    #[test]
    fn a_figure_with_no_head_node_gives_no_head() {
        let mut world = World::new();
        let figure = world.spawn(Transform::from_translation(MARK)).id();
        world.spawn((Name::new("neck"), Transform::default(), ChildOf(figure)));
        let place = world
            .run_system_once(
                move |children: Query<&Children>, names: Query<&Name>, transforms: TransformHelper| {
                    head_transform(figure, &children, &names, &transforms)
                },
            )
            .unwrap();
        assert!(place.is_none());
    }

    #[test]
    fn a_shallower_named_node_wins_after_the_hierarchy_branches() {
        let mut world = World::new();
        let figure = world.spawn_empty().id();
        let model = world.spawn(ChildOf(figure)).id();
        let branch = world.spawn(ChildOf(model)).id();
        world.spawn((Name::new("head"), ChildOf(branch)));
        let head = world.spawn((Name::new("Head"), ChildOf(model))).id();
        let found = world
            .run_system_once(move |children: Query<&Children>, names: Query<&Name>| {
                node_named(figure, "head", &children, &names)
            })
            .unwrap();
        assert_eq!(found, Some(head));
    }

    /// The up-to-date read follows a move made since the last propagation (`UpdateTransforms` 0x00548ED0 remakes a
    /// moved object's matrices before the read), where the propagated `GlobalTransform` still holds the place before
    /// the move.
    #[test]
    fn a_node_moved_since_the_propagation_is_read_where_it_now_stands() {
        let mut app = App::new();
        app.add_plugins(bevy::transform::TransformPlugin);
        let (figure, head) = figure_drawn_this_frame(app.world_mut());
        app.update();
        let moved = MARK + Vec3::X;
        app.world_mut().get_mut::<Transform>(figure).unwrap().translation = moved;
        let world = app.world_mut();
        let last = crate::coords::to_game(world.get::<GlobalTransform>(head).unwrap().translation());
        let now = world
            .run_system_once(move |transforms: TransformHelper| {
                crate::coords::to_game(world_transform(&transforms, head).unwrap().translation())
            })
            .unwrap();
        let height = Vec3::new(0.0, 0.0, NECK + HEAD_OVER_NECK);
        assert!(
            last.distance(MARK + height) < 1e-4,
            "{last:?}: the propagated place, before the move"
        );
        assert!(now.distance(moved + height) < 1e-4, "{now:?}: where it now stands");
    }
}
