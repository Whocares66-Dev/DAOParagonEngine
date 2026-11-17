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
//!
//! And the tint a mesh node's material is given (`ObjectNodeMesh::SetTintColor`, 0x0055A970).
//!
//! And the field of a node, or of its object, a clip's channel writes by its tag (`ObjectNode::GetExportValue`,
//! 0x0055DBE0).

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

/// What a mesh node's tint channel of 1 or more is made (the float at 0x00AF8E28, loaded at 0x0055A9D9): the
/// shaders divide the colour by one less the tint's rgb, so a channel is kept under 1.
pub const TINT_CHANNEL_CAP: f32 = 0.98;

/// `GraphicsStructures::ObjectNodeMesh::SetTintColor` (0x0055A970, slot +0x24 of a mesh node, inherited by
/// `ObjectNodeVFXMesh`, which `Object::ApplyTintColor` 0x005452C0 calls for each node): the four floats `tint` handed
/// to the node have each of their r, g and b of 1 or more made [`TINT_CHANNEL_CAP`], in place (the `FCOM` of 1 and
/// `TEST AH, 0x41` / `JP` at 0x0055A9D5, 0x0055A9E8, 0x0055A9F9: a channel above or equal to 1 is stored over, one
/// below 1 or NaN is not); the alpha is left as given. Then the node's material instance (+0x150 of the node,
/// `this - 0x30`, 0x0055AA0A), when it has one, has its `mml_vTintColor` set to them (`SetParameter` 0x004F3F40, CALL
/// 0x0055AA19): the caller writes `tint` to the material it holds. The clamp is done with or without one, and as
/// `ApplyTintColor` hands every node the one buffer and keeps it after (0x0054531A), the object's own tint is the
/// clamped one once it has a mesh node.
///
/// Left: 0x0055A993-0x0055A9C7, the parameter's name built once into a static `wstring` (with its `atexit`); the
/// cookie and the exception frame; the answer in AL (1 with a material instance 0x0055AA1E, 0 without 0x0055AA33),
/// which `ApplyTintColor` discards: its `CALL EAX` at 0x0054530A is followed by `ADD ESI, 1` at 0x0054530C.
pub fn set_tint_color(tint: &mut [f32; 4]) {
    for channel in &mut tint[..3] {
        if *channel >= 1.0 {
            *channel = TINT_CHANNEL_CAP;
        }
    }
}

/// A node's own field, as a clip's channel is bound to it (`ObjectNode::GetExportValue` 0x0055DBE0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeField {
    /// The node's rotation, its +0xE0 (0x0055DBFC).
    Rotation,
    /// The node's translation, its +0x120 (0x0055DC04).
    Translation,
    /// The node's scale, its +0x110 (0x0055DC0C).
    Scale,
}

/// A field of the object a node belongs to (the object at the node's +0x154), as a clip's channel is bound to it
/// (`ObjectNode::GetExportValue` 0x0055DBE0). The offsets are from the object itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectField {
    /// The least corner of the object's box, its +0x140 (0x0055DC39).
    MinBBox,
    /// The greatest corner of the object's box, its +0x150 (0x0055DC46).
    MaxBBox,
    /// The object's turn, its +0x120 (0x0055DC14): [`crate::rendering::scene_object::ObjectPlacement::orientation`].
    Rotation,
    /// The object's place, its +0x100 (0x0055DC21): [`crate::rendering::scene_object::ObjectPlacement::place`].
    Translation,
    /// The object's uniform scale, its +0x5C (0x0055DC2E): [`crate::rendering::scene_object::ObjectPlacement::scale`].
    Scale,
}

/// What `ObjectNode::GetExportValue` (0x0055DBE0) answers for a tag: the field, and by its owner the byte the function
/// writes beside it (0 for the node's own, 0x0055DBE7; 1 for its object's, 0x0055DC51).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportValue {
    Node(NodeField),
    Object(ObjectField),
}

impl ExportValue {
    /// The byte written through the function's second argument (0x0055DC5C): whether the field is the object's, not
    /// the node's.
    pub fn owner_value(self) -> bool {
        matches!(self, Self::Object(_))
    }
}

/// `GraphicsStructures::ObjectNode::GetExportValue` (0x0055DBE0, slot +0x38 of a node, as
/// `ObjectNodeBlueprint::BindExportValues` 0x00571F90 calls it for each of the node's exports): the field a clip's
/// channel of tag `parameter` writes, which the object's animation then writes through as it stands, with no setter run.
///
/// Tags 0, 1 and 27 (Rotation, Translation, Scale) are the node's own rotation, translation and scale. Tags 4, 5 and 26
/// (GOBRotation, GOBTranslation, GOBScale) are not the node's at all: they are the turn, place and uniform scale of
/// the object the node belongs to, and tags 2 and 3 (MinBBox, MaxBBox) the corners of that object's box, whichever of
/// the object's nodes exports them. Any other tag names no field (the null of 0x0055DBE5: a tag above 27 by the test
/// at 0x0055DBE9, the tags 6 to 25 by the table at 0x0055DC88); those are the node kinds' own, each asked before this
/// (`ObjectNodeEmitter::GetExportValue` 0x0053DAD0, `ObjectNodeVFXMesh::GetExportValue` 0x00559FC0,
/// `ObjectNodePointLight::GetExportValue` 0x0053C890).
///
/// The owner byte ([`ExportValue::owner_value`]) has no reader: the binder hands every call the same stack byte
/// (0x005720C1) and never reads it back, and binds an object's field exactly as a node's.
///
/// Left: the null test of the byte's pointer (0x0055DC57), which the binder never passes null. Left to the object: what a
/// key written to its fields then does. Its place and turn are set again by its attachment at each owed update, before
/// its nodes are made (`ObjectAttachDependency::Update` 0x00568DB0, the two calls at 0x00568ECB and 0x00568EDE inside
/// `Object::UpdateTransforms` 0x00548ED0), so on an attached effect a GOBRotation or GOBTranslation key does not show,
/// and Paragon's effects, each placed by its parent, drive nothing by them; one on an object with no attachment would
/// place it in the world, which no effect here does. A GOBScale key is the object's scale as `UpdateTransforms` reads
/// it (0x00548FC4) and a box key the corners `UpdateBoundsBoxAndExports` 0x005476A0 copies to the node it holds at +0x250: neither is
/// driven, Paragon holding no keyed scale or box for an effect's object.
pub fn get_export_value(parameter: u32) -> Option<ExportValue> {
    use crate::rendering::emitter::tag;
    Some(match parameter {
        tag::ROTATION => ExportValue::Node(NodeField::Rotation),
        tag::TRANSLATION => ExportValue::Node(NodeField::Translation),
        tag::SCALE => ExportValue::Node(NodeField::Scale),
        tag::MIN_BBOX => ExportValue::Object(ObjectField::MinBBox),
        tag::MAX_BBOX => ExportValue::Object(ObjectField::MaxBBox),
        tag::GOB_ROTATION => ExportValue::Object(ObjectField::Rotation),
        tag::GOB_TRANSLATION => ExportValue::Object(ObjectField::Translation),
        tag::GOB_SCALE => ExportValue::Object(ObjectField::Scale),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rendering::emitter::tag;

    /// ObjectNode::GetExportValue 0x0055DBE0: tag 0 is the node's own rotation (LEA of +0xE0 at 0x0055DBFC), the owner
    /// byte left 0 (0x0055DBE7).
    #[test]
    fn get_export_value_0x0055dbe0_rotation_is_the_nodes_own() {
        let field = get_export_value(tag::ROTATION).expect("a field");
        assert_eq!(field, ExportValue::Node(NodeField::Rotation));
        assert!(!field.owner_value());
        assert_eq!(get_export_value(0), Some(field));
    }

    /// 0x0055DBE0: tag 1 is the node's own translation (LEA of +0x120 at 0x0055DC04), the owner byte left 0.
    #[test]
    fn get_export_value_0x0055dbe0_translation_is_the_nodes_own() {
        let field = get_export_value(tag::TRANSLATION).expect("a field");
        assert_eq!(field, ExportValue::Node(NodeField::Translation));
        assert!(!field.owner_value());
        assert_eq!(get_export_value(1), Some(field));
    }

    /// 0x0055DBE0: tag 27 is the node's own scale (LEA of +0x110 at 0x0055DC0C), the owner byte left 0.
    #[test]
    fn get_export_value_0x0055dbe0_scale_is_the_nodes_own() {
        let field = get_export_value(tag::SCALE).expect("a field");
        assert_eq!(field, ExportValue::Node(NodeField::Scale));
        assert!(!field.owner_value());
        assert_eq!(get_export_value(27), Some(field));
    }

    /// 0x0055DBE0: tag 4 is the turn of the node's object (the object read at 0x0055DC14, +0x120 of it at 0x0055DC1A),
    /// not the node's rotation, and the owner byte is 1 (0x0055DC51).
    #[test]
    fn get_export_value_0x0055dbe0_gob_rotation_is_the_objects_turn() {
        let field = get_export_value(tag::GOB_ROTATION).expect("a field");
        assert_eq!(field, ExportValue::Object(ObjectField::Rotation));
        assert_ne!(Some(field), get_export_value(tag::ROTATION));
        assert!(field.owner_value());
        assert_eq!(get_export_value(4), Some(field));
    }

    /// 0x0055DBE0: tag 5 is the place of the node's object (+0x100 of it, 0x0055DC27), not the node's translation, and
    /// the owner byte is 1.
    #[test]
    fn get_export_value_0x0055dbe0_gob_translation_is_the_objects_place() {
        let field = get_export_value(tag::GOB_TRANSLATION).expect("a field");
        assert_eq!(field, ExportValue::Object(ObjectField::Translation));
        assert_ne!(Some(field), get_export_value(tag::TRANSLATION));
        assert!(field.owner_value());
        assert_eq!(get_export_value(5), Some(field));
    }

    /// 0x0055DBE0: tag 26 is the uniform scale of the node's object (+0x5C of it, 0x0055DC34), not the node's scale,
    /// and the owner byte is 1.
    #[test]
    fn get_export_value_0x0055dbe0_gob_scale_is_the_objects_scale() {
        let field = get_export_value(tag::GOB_SCALE).expect("a field");
        assert_eq!(field, ExportValue::Object(ObjectField::Scale));
        assert_ne!(Some(field), get_export_value(tag::SCALE));
        assert!(field.owner_value());
        assert_eq!(get_export_value(26), Some(field));
    }

    /// 0x0055DBE0: tags 2 and 3 are the least and greatest corners of the object's box (+0x140 at 0x0055DC3F, +0x150 at
    /// 0x0055DC4C), each with the owner byte 1.
    #[test]
    fn get_export_value_0x0055dbe0_the_box_tags_are_the_objects_corners() {
        let least = get_export_value(tag::MIN_BBOX).expect("a field");
        let greatest = get_export_value(tag::MAX_BBOX).expect("a field");
        assert_eq!(least, ExportValue::Object(ObjectField::MinBBox));
        assert_eq!(greatest, ExportValue::Object(ObjectField::MaxBBox));
        assert!(least.owner_value() && greatest.owner_value());
        assert_eq!(
            (get_export_value(2), get_export_value(3)),
            (Some(least), Some(greatest))
        );
    }

    /// 0x0055DBE0: any other tag names no field (EAX stays the null of 0x0055DBE5): a tag above 27 by the `JA` at
    /// 0x0055DBEC, the tags 6 to 25 by the table at 0x0055DC88. Those are the node kinds' own (an emitter's, a light's,
    /// a VFX mesh's, a remote material's).
    #[test]
    fn get_export_value_0x0055dbe0_any_other_tag_names_no_field() {
        for parameter in 6..=25 {
            assert_eq!(get_export_value(parameter), None, "tag {parameter}");
        }
        for parameter in [
            28,
            tag::COLOUR_MULTIPLIER,
            tag::REMOTE_TINT,
            tag::MATERIAL_COLOUR,
            tag::SPLAT_COLOUR_MULTIPLIER,
            38,
            u32::MAX,
        ] {
            assert_eq!(get_export_value(parameter), None, "tag {parameter}");
        }
    }

    /// 0x0055DBE0: of the tags 0 to 27 exactly eight name a field, and the owner byte is 1 for exactly the five that
    /// go by the object (the `MOV DL, 0x1` at 0x0055DC51, reached only from the five reads of node +0x154) and 0 for
    /// the three LEAs of the node itself.
    #[test]
    fn get_export_value_0x0055dbe0_the_owner_byte_is_set_for_the_objects_fields_alone() {
        let named: Vec<(u32, bool)> = (0..=27)
            .filter_map(|parameter| get_export_value(parameter).map(|field| (parameter, field.owner_value())))
            .collect();
        assert_eq!(
            named,
            [
                (0, false),
                (1, false),
                (2, true),
                (3, true),
                (4, true),
                (5, true),
                (26, true),
                (27, false)
            ]
        );
    }

    /// ObjectNodeMesh::SetTintColor 0x0055A970: a channel above 1 is made TINT_CHANNEL_CAP (C0 alone, the stores at
    /// 0x0055A9E4, 0x0055A9F4 and 0x0055AA03).
    #[test]
    fn set_tint_color_0x0055a970_a_channel_above_one_is_capped() {
        let mut tint = [1.5, 2.0, 100.0, 0.5];
        set_tint_color(&mut tint);
        assert_eq!(tint, [TINT_CHANNEL_CAP, TINT_CHANNEL_CAP, TINT_CHANNEL_CAP, 0.5]);
    }

    /// 0x0055A970: a channel of exactly 1 is capped too (C3 alone, odd parity, the store taken).
    #[test]
    fn set_tint_color_0x0055a970_a_channel_of_one_is_capped() {
        let mut tint = [1.0, 1.0, 1.0, 0.5];
        set_tint_color(&mut tint);
        assert_eq!(tint, [TINT_CHANNEL_CAP, TINT_CHANNEL_CAP, TINT_CHANNEL_CAP, 0.5]);
    }

    /// 0x0055A970: a channel below 1 is left exactly as given (neither flag, JP past the store), the negative ones too.
    #[test]
    fn set_tint_color_0x0055a970_a_channel_below_one_is_kept() {
        let mut tint = [0.99, 0.0, -3.0, 0.5];
        set_tint_color(&mut tint);
        assert_eq!(tint, [0.99, 0.0, -3.0, 0.5]);
        let mut tint = [0.999_999_94, 0.98, 0.5, 0.5];
        set_tint_color(&mut tint);
        assert_eq!(tint, [0.999_999_94, 0.98, 0.5, 0.5]);
    }

    /// 0x0055A970: a NaN channel is kept (unordered sets C0 and C3 both, even parity, JP taken), in all three channels:
    /// the blue's test at 0x0055A9FE is the same as the others', whatever the decompile shows.
    #[test]
    fn set_tint_color_0x0055a970_a_nan_channel_is_kept() {
        for channel in 0..3 {
            let mut tint = [0.5; 4];
            tint[channel] = f32::NAN;
            set_tint_color(&mut tint);
            assert!(tint[channel].is_nan(), "channel {channel}");
            for other in (0..4).filter(|&c| c != channel) {
                assert_eq!(tint[other], 0.5, "channel {channel}, other {other}");
            }
        }
    }

    /// 0x0055A970: each channel is tested on its own; only those at 1 or more change.
    #[test]
    fn set_tint_color_0x0055a970_each_channel_is_capped_on_its_own() {
        let mut tint = [1.2, 0.3, 1.0, 0.5];
        set_tint_color(&mut tint);
        assert_eq!(tint, [TINT_CHANNEL_CAP, 0.3, TINT_CHANNEL_CAP, 0.5]);
        let mut tint = [0.3, 4.0, 0.7, 0.5];
        set_tint_color(&mut tint);
        assert_eq!(tint, [0.3, TINT_CHANNEL_CAP, 0.7, 0.5]);
    }

    /// 0x0055A970: the alpha (+0xC of the buffer) is never touched, whatever its value.
    #[test]
    fn set_tint_color_0x0055a970_the_alpha_is_left_as_given() {
        for alpha in [0.0, 0.85, 1.0, 2.0, f32::NAN] {
            let mut tint = [2.0, 2.0, 2.0, alpha];
            set_tint_color(&mut tint);
            assert_eq!(tint[3].to_bits(), alpha.to_bits(), "alpha {alpha}");
        }
    }

    /// 0x0055A970 under ApplyTintColor 0x005452C0: the clamp is written into the caller's buffer, so the buffer handed to the
    /// next node, and the one the object copies after the loop (0x0054531A), is the clamped one.
    #[test]
    fn set_tint_color_0x0055a970_the_callers_buffer_is_clamped() {
        let mut object = crate::rendering::scene_object::ObjectTint {
            rgb: [0.0; 3],
            alpha: 1.0,
        };
        let mut buffer = object.set_tint_color([1.5, 0.25, 1.0]);
        set_tint_color(&mut buffer);
        assert_eq!(buffer, [TINT_CHANNEL_CAP, 0.25, TINT_CHANNEL_CAP, 1.0]);
    }

    /// 0x0055A970 for every node of ApplyTintColor's loop (0x005452E3), each handed the one buffer: a second node finds
    /// it already clamped and sets the same values, since the cap is below 1.
    #[test]
    fn set_tint_color_0x0055a970_every_node_sets_the_same_values() {
        let mut buffer = [3.0, 0.5, 1.0, 0.7];
        set_tint_color(&mut buffer);
        let first = buffer;
        set_tint_color(&mut buffer);
        assert_eq!(buffer, first);
    }

    /// 0x0055A970: what the material's `mml_vTintColor` is set to (the buffer pushed at 0x0055AA13, after the stores) is
    /// the clamped colour with the alpha as given, not the colour the object was handed.
    #[test]
    fn set_tint_color_0x0055a970_the_material_is_given_the_clamped_tint() {
        let mut object = crate::rendering::scene_object::ObjectTint {
            rgb: [0.0; 3],
            alpha: 0.6,
        };
        let mut for_material = object.anim_base_set_tint_color([2.0, 1.0, 0.5]).unwrap();
        set_tint_color(&mut for_material);
        assert_eq!(for_material, [TINT_CHANNEL_CAP, TINT_CHANNEL_CAP, 0.5, 0.6]);
    }

    /// 0x0055A970 under `PartyPickerEntry::RefreshTint` 0x00765830: the picker's colour and its unavailable amount, all
    /// below 1, reach the material as the entry gave them.
    #[test]
    fn set_tint_color_0x0055a970_the_pickers_tint_is_set_as_given() {
        let mut held = crate::rendering::scene_object::ObjectTint {
            rgb: [0.3; 3],
            alpha: 0.0,
        };
        let mut applied =
            crate::game::party::picker_entry::refresh_tint(&mut held, crate::game::party::membership::UNAVAILABLE);
        let given = applied;
        set_tint_color(&mut applied);
        assert_eq!(applied, given);
        assert_eq!(applied[3], crate::game::party::picker_entry::PICKER_UNAVAILABLE_TINT);
    }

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
