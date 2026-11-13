//! What an object node's world matrix is taken from, by its physics actor (`GraphicsStructures::ObjectNode::
//! UpdateWorldTransform`, 0x0055E9D0), as a pure rule.
//!
//! The node's actor (+0x15C) has a type (`PhysicsActor` +0x40, read through slot 0x34 at 0x0055EA03): 0 dynamic,
//! 1 kinematic, 2 static (`IsDynamic` 0x0081CE50, `IsKinematic` 0x0081F0D0, `IsStatic` 0x0081F0E0). The shipped `.phy`
//! files only give 1 and 2 (core's `Collision.h` `objectType`), so Paragon's PhysX 5 host (`ControllerScene`,
//! native/physx_queries.cpp) makes static actors and kinematic `PxRigidDynamic`s and does not step the scene: its
//! counterpart of a dynamic actor's `GetGlobalPose` (0x0081DD10, slot 8) is `PxRigidActor::getGlobalPose`, of the node's
//! pose-changed byte (+0x160, set by `FetchResults` 0x00822E20 for each actor that moved) `PxActiveTransform` of
//! `PxScene::getActiveActors` after `fetchResults`, and of the kinematic `SetGlobalPose` (0x0081E860, slot 0xC)
//! `PxRigidDynamic::setKinematicTarget` while the scene steps (`moveGlobalPose`) and `PxRigidActor::setGlobalPose`
//! otherwise.

/// `PhysicsActor` +0x40.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorType {
    Dynamic = 0,
    Kinematic = 1,
    Static = 2, // IsStatic 0x0081F0E0
}

/// Where a node's world matrices (+0x60 and +0xA0) come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeWorld {
    /// Composed from the parent's world matrix and the node's own parts (0x0055EA6E): a node with no actor, or one whose
    /// actor is kinematic or static.
    Composed,
    /// The dynamic actor's global pose, then +0xA0 is the scene's matrix times it (0x0055EA2F, 0x0055EA59).
    FromActor,
    /// Both matrices keep their old values: a dynamic actor that has not moved since the last update (0x0055EA13).
    Unchanged,
}

/// What one update of a node does: where its world comes from, and whether its actor is set to the node's pose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NodeUpdate {
    pub world: NodeWorld,
    /// The kinematic actor is given the node's world matrix with the owner's scale divided out (0x0055EBC1).
    pub set_actor_pose: bool,
}

/// `ObjectNode::UpdateWorldTransform` (0x0055E9D0) for a node whose actor is of `actor` type (`None`: no actor,
/// 0x0055E9FC), with `pose_changed` its byte +0x160, which a dynamic actor's update clears (0x0055EA13).
pub fn update_world_transform(actor: Option<ActorType>, pose_changed: &mut bool) -> NodeUpdate {
    let world = match actor {
        None | Some(ActorType::Kinematic | ActorType::Static) => NodeWorld::Composed,
        Some(ActorType::Dynamic) if *pose_changed => {
            *pose_changed = false;
            NodeWorld::FromActor
        }
        Some(ActorType::Dynamic) => NodeWorld::Unchanged,
    };
    NodeUpdate {
        world,
        set_actor_pose: actor == Some(ActorType::Kinematic),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ObjectNode::UpdateWorldTransform 0x0055E9D0: a node with no actor (0x0055E9FC) or with a kinematic or static one
    /// (0x0055EA0B) composes its world from its own parts, and only the kinematic actor is set to it (0x0055EBC1).
    #[test]
    fn update_world_transform_0x0055e9d0_composes_the_world_of_a_node_without_a_dynamic_actor() {
        let mut changed = true;
        let none = update_world_transform(None, &mut changed);
        assert_eq!((none.world, none.set_actor_pose), (NodeWorld::Composed, false));
        let kinematic = update_world_transform(Some(ActorType::Kinematic), &mut changed);
        assert_eq!((kinematic.world, kinematic.set_actor_pose), (NodeWorld::Composed, true));
        let fixed = update_world_transform(Some(ActorType::Static), &mut changed);
        assert_eq!((fixed.world, fixed.set_actor_pose), (NodeWorld::Composed, false));
        assert!(changed, "only a dynamic actor's update clears the byte");
    }

    /// 0x0055E9D0 (the dynamic node's world from the actor's pose, 0x0055EA2F) for a dynamic actor: while its pose-changed byte (+0x160) is set the node takes the actor's global pose and
    /// the byte is cleared; with the byte clear (0x0055EA13) the matrices keep their values. Children follow (0x0055EC4F, 0x0055EC6B:
    /// Bevy's transform propagation).
    #[test]
    fn update_world_transform_0x0055e9d0_a_dynamic_actor_drives_the_node_once_per_change() {
        let mut changed = true;
        let first = update_world_transform(Some(ActorType::Dynamic), &mut changed);
        assert_eq!((first.world, first.set_actor_pose), (NodeWorld::FromActor, false));
        assert!(!changed);
        assert_eq!(
            update_world_transform(Some(ActorType::Dynamic), &mut changed).world,
            NodeWorld::Unchanged
        );
    }
}
