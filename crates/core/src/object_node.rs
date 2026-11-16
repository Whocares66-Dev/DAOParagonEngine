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
//! `PxRigidDynamic::setKinematicTarget` in a scene that is stepped (`MoveActorGlobalPose` 0x0082C480, the scene's byte
//! +0xAC set when it is made, 0x0082DB26) and `PxRigidActor::setGlobalPose` in one that never is
//! (`SetActorGlobalPose` 0x0082C580), as Paragon's.
//!
//! And the value an emitter node's material is given from its object's user parameters
//! (`ObjectNodeEmitter::SetUserParameters`, 0x005413E0).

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

/// `GraphicsStructures::ObjectNodeEmitter::SetUserParameters` (0x005413E0): the value an emitter's material instance has
/// its `mml_vUserColorMultiplier` (the name at 0x00AF7F00) set to (`SetParameter` 0x004F3F40, CALL 0x0054149C, which
/// writes it in place of the material's own), from `params`, its object's user parameter map, or `None` where the
/// parameter is not written. The emitter's blueprint (+0x190) names its parameter at +0x2F0 (copied at 0x00541437); an
/// empty name (0x00541441) writes nothing, nor does a name the map lacks (`find_pair` 0x004C5BF0, its found byte tested
/// at 0x0054146A) or an emitter with no material instance (+0x150 of the node, `this - 0x30`, 0x00541470). The map is a
/// `hash_map` of `wstring` keys hashed and compared as stored (`find` 0x00A28B50: `Crc32Wide` of the raw characters and a
/// characterwise compare), so the name must match exactly. The map holds a name once; `params` is its entries, and of one holding a name twice
/// the first is taken (which the map keeps is its filler's, not this function's).
///
/// Left: 0x0054141A, 0x00541475-0x005414BB: the name's two temporary strings. 0x00541493: the value is the map's
/// (`StringMap::GetValueOrDefault` 0x00569BA0 of the found entry). 0x00541480: `SetParameter`'s third argument, how a new
/// provider is made. 0x005413F1, 0x005414D4: the cookie and the exception frame.
pub fn set_user_parameters<'a, V>(
    user_param_name: &str,
    has_material_instance: bool,
    params: &'a [(String, V)],
) -> Option<&'a V> {
    if user_param_name.is_empty() || !has_material_instance {
        return None;
    }
    params
        .iter()
        .find(|(name, _)| name == user_param_name)
        .map(|(_, value)| value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params() -> Vec<(String, [f32; 4])> {
        vec![
            (String::new(), [9.0, 9.0, 9.0, 9.0]),
            ("flame".into(), [0.5, 0.25, 2.0, 1.0]),
            ("smoke".into(), [3.0, 1.0, 0.5, 0.75]),
        ]
    }

    /// ObjectNodeEmitter::SetUserParameters 0x005413E0: an emitter that names no parameter writes nothing (the length
    /// test at 0x00541441), even when the map has an entry under the empty name.
    #[test]
    fn set_user_parameters_0x005413e0_an_empty_name_writes_nothing() {
        assert_eq!(set_user_parameters("", true, &params()), None);
    }

    /// 0x005413E0: a named parameter the map holds, on an emitter with a material instance, is written with the map's
    /// value (GetValueOrDefault 0x00569BA0 into SetParameter 0x004F3F40, CALL 0x0054149C).
    #[test]
    fn set_user_parameters_0x005413e0_a_held_name_writes_its_value() {
        assert_eq!(
            set_user_parameters("flame", true, &params()),
            Some(&[0.5, 0.25, 2.0, 1.0])
        );
        assert_eq!(
            set_user_parameters("smoke", true, &params()),
            Some(&[3.0, 1.0, 0.5, 0.75])
        );
    }

    /// 0x005413E0: the value written is the map's entry itself, unscaled by anything of the emitter's, since SetParameter
    /// replaces the parameter's provider (0x004F3FA3) or sets a new one (0x004F3FCE) in place of the material's own.
    #[test]
    fn set_user_parameters_0x005413e0_the_value_replaces_and_does_not_multiply() {
        let map = params();
        let written = set_user_parameters("flame", true, &map).expect("written");
        assert!(std::ptr::eq(written, &map[1].1), "the map's own entry, not a product");
    }

    /// 0x005413E0: a name the map lacks writes nothing (find_pair 0x004C5BF0's found byte, 0x0054146A).
    #[test]
    fn set_user_parameters_0x005413e0_a_name_the_map_lacks_writes_nothing() {
        assert_eq!(set_user_parameters("embers", true, &params()), None);
        assert_eq!(
            set_user_parameters("flame", true, &Vec::<(String, [f32; 4])>::new()),
            None
        );
    }

    /// 0x005413E0: names are matched exactly (find 0x00A28B50 hashes the raw characters with Crc32Wide and compares them
    /// characterwise): another case, or a prefix, is another name.
    #[test]
    fn set_user_parameters_0x005413e0_names_match_exactly() {
        assert_eq!(set_user_parameters("Flame", true, &params()), None);
        assert_eq!(set_user_parameters("FLAME", true, &params()), None);
        assert_eq!(set_user_parameters("flam", true, &params()), None);
        assert_eq!(set_user_parameters("flame ", true, &params()), None);
    }

    /// 0x005413E0: an emitter with no material instance (this - 0x30 null, 0x00541470) writes nothing, its name held or not.
    #[test]
    fn set_user_parameters_0x005413e0_no_material_instance_writes_nothing() {
        assert_eq!(set_user_parameters("flame", false, &params()), None);
        assert_eq!(set_user_parameters("", false, &params()), None);
    }

    /// 0x005413E0: the write is to the emitter node's own instance whatever its kind (the function is inherited unchanged
    /// by the sprite, physics sprite, mesh and linked emitters and tests no kind); what a kind draws with is its own.
    #[test]
    fn set_user_parameters_0x005413e0_writes_the_nodes_instance_of_any_kind() {
        // The rule takes no kind: the same name and instance give the same write for every emitter kind.
        let map = params();
        for _kind in ["sprite", "physics sprite", "mesh", "sprite linked"] {
            assert_eq!(set_user_parameters("smoke", true, &map), Some(&[3.0, 1.0, 0.5, 0.75]));
        }
    }

    /// 0x005413E0: each emitter's write is its own (SetParameter on [this - 0x30] alone, 0x00541493): emitters of one
    /// object naming different parameters take different values, and one naming none is left as it was.
    #[test]
    fn set_user_parameters_0x005413e0_each_emitter_takes_its_own_value() {
        let map = params();
        let writes: Vec<_> = ["flame", "smoke", "", "flame"]
            .iter()
            .map(|name| set_user_parameters(name, true, &map).copied())
            .collect();
        assert_eq!(
            writes,
            vec![
                Some([0.5, 0.25, 2.0, 1.0]),
                Some([3.0, 1.0, 0.5, 0.75]),
                None,
                Some([0.5, 0.25, 2.0, 1.0])
            ]
        );
    }

    /// 0x005413E0: of entries naming one parameter twice, the first is the one written.
    #[test]
    fn set_user_parameters_0x005413e0_a_name_given_twice_takes_the_first() {
        let map = vec![("flame".to_string(), 1), ("flame".to_string(), 2)];
        assert_eq!(set_user_parameters("flame", true, &map), Some(&1));
    }

    /// ObjectNode::UpdateWorldTransform 0x0055E9D0: a node with no actor (+0x15C null, 0x0055E9FC) composes its world from
    /// its own parts and sets no actor's pose; its byte +0x160 is left as it was.
    #[test]
    fn update_world_transform_0x0055e9d0_a_node_without_an_actor_composes_its_world() {
        for byte in [true, false] {
            let mut changed = byte;
            let update = update_world_transform(None, &mut changed);
            assert_eq!(
                update,
                NodeUpdate {
                    world: NodeWorld::Composed,
                    set_actor_pose: false
                }
            );
            assert_eq!(changed, byte);
        }
    }

    /// 0x0055E9D0: a kinematic or static actor (slot 0x34 non-zero, 0x0055EA0B) has the node compose its world, and the
    /// pose-changed byte (+0x160) is neither read nor cleared on that path.
    #[test]
    fn update_world_transform_0x0055e9d0_a_kinematic_or_static_actor_composes_and_keeps_the_byte() {
        for actor in [ActorType::Kinematic, ActorType::Static] {
            for byte in [true, false] {
                let mut changed = byte;
                assert_eq!(
                    update_world_transform(Some(actor), &mut changed).world,
                    NodeWorld::Composed
                );
                assert_eq!(changed, byte, "{actor:?}");
            }
        }
    }

    /// 0x0055E9D0: only a kinematic actor (type 1, the compare at 0x0055EB99) is set to the node's pose (slot 0xC,
    /// 0x0055EC33); a static or dynamic actor and a node with no actor are not.
    #[test]
    fn update_world_transform_0x0055e9d0_only_a_kinematic_actor_is_set_to_the_node() {
        let cases = [
            (None, false),
            (Some(ActorType::Dynamic), false),
            (Some(ActorType::Kinematic), true),
            (Some(ActorType::Static), false),
        ];
        for (actor, set) in cases {
            for byte in [true, false] {
                let mut changed = byte;
                assert_eq!(
                    update_world_transform(actor, &mut changed).set_actor_pose,
                    set,
                    "{actor:?}"
                );
            }
        }
    }

    /// 0x0055E9D0: a dynamic actor whose pose-changed byte (+0x160) is set has it cleared (0x0055EA1F) and the node takes
    /// the actor's global pose (slot 8, 0x0055EA2F).
    #[test]
    fn update_world_transform_0x0055e9d0_a_moved_dynamic_actor_gives_its_pose_and_clears_the_byte() {
        let mut changed = true;
        let update = update_world_transform(Some(ActorType::Dynamic), &mut changed);
        assert_eq!(
            update,
            NodeUpdate {
                world: NodeWorld::FromActor,
                set_actor_pose: false
            }
        );
        assert!(!changed);
    }

    /// 0x0055E9D0: a dynamic actor whose byte +0x160 is clear leaves both world matrices as they were (0x0055EA13 to
    /// 0x0055EB99), and the byte stays clear.
    #[test]
    fn update_world_transform_0x0055e9d0_an_unmoved_dynamic_actor_leaves_the_world() {
        let mut changed = false;
        let update = update_world_transform(Some(ActorType::Dynamic), &mut changed);
        assert_eq!(
            update,
            NodeUpdate {
                world: NodeWorld::Unchanged,
                set_actor_pose: false
            }
        );
        assert!(!changed);
    }

    /// 0x0055E9D0 with FetchResults (0x00822E20), which sets the byte for an actor that moved: the node takes the actor's
    /// pose once per setting, not on every update after it.
    #[test]
    fn update_world_transform_0x0055e9d0_a_dynamic_actor_drives_the_node_once_per_move() {
        let mut changed = true;
        let worlds: Vec<_> = [false, false, true, false]
            .into_iter()
            .map(|moved_since| {
                let world = update_world_transform(Some(ActorType::Dynamic), &mut changed).world;
                changed |= moved_since;
                world
            })
            .collect();
        assert_eq!(
            worlds,
            [
                NodeWorld::FromActor,
                NodeWorld::Unchanged,
                NodeWorld::Unchanged,
                NodeWorld::FromActor
            ]
        );
    }
}
