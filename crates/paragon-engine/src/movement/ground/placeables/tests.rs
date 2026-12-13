use super::*;
use crate::scripting::Draws;
use crate::world::doors::PlaceableRest;
use paragon_core::world::state::object_table::ObjectId;

#[test]
fn kinematic_bindings_follow_late_props_renamed_nodes_and_replaced_scenes() {
    const OWNER: u32 = 7;
    const PROP: u32 = 0;
    fn register(ground: &Ground) {
        let mut prop = Prop {
            owner: OWNER,
            blocks_sight: false,
            placed: Pose::default(),
            shapes: vec![PropShape::new(
                Pose::default(),
                Some("doorlow".to_owned()),
                Pose::default(),
                Pose::default(),
                PropShapeKind::Box {
                    half_extents: Vec3::ONE,
                    box_index: 0,
                },
                4,
                Vec3::ZERO,
            )],
            world_aabb: Aabb::EMPTY,
            written: None,
            on: true,
            kinematic: Some(Arc::new([KinematicNode {
                actor: "DoorLow".to_owned(),
                key: "doorlow".to_owned(),
            }])),
        };
        prop.refresh_bounds();
        ground.0.props.lock().unwrap().insert(PROP, prop);
    }
    fn offset(ground: &Ground) -> Vec3 {
        Vec3::from_array(ground.0.props.lock().unwrap()[&PROP].shapes[0].node.translation)
    }

    let ground = Ground::empty();
    let mut world = World::new();
    world.insert_resource(ground.clone());
    world.init_resource::<Objects>();
    let owner = world.spawn(ObjectId(OWNER)).id();
    let drawing = world
        .spawn((
            Draws(owner),
            GlobalTransform::IDENTITY,
            PlaceableRest(HashMap::default()),
        ))
        .id();
    let node = world
        .spawn((
            Name::new("doorlow"),
            GlobalTransform::from_translation(Vec3::X),
            ChildOf(drawing),
        ))
        .id();

    world.run_system_cached(kinematic_shapes).unwrap();
    register(&ground);
    world.run_system_cached(kinematic_shapes).unwrap();
    assert_eq!(offset(&ground), Vec3::ZERO);

    world.entity_mut(node).insert(Name::new("DoorLow"));
    world.run_system_cached(kinematic_shapes).unwrap();
    assert_eq!(offset(&ground), Vec3::X);

    let replacement = Ground::empty();
    register(&replacement);
    world.insert_resource(replacement.clone());
    world.run_system_cached(kinematic_shapes).unwrap();
    assert_eq!(offset(&replacement), Vec3::X);
}

#[test]
fn corpse_box_correction_reaches_native_cursor_raycast() {
    use super::super::tests::{PHY_BOX, phy_with_box_dimensions};
    const PHY_MASK_ITEMS: u32 = 6065;
    let phy = phy_with_box_dimensions(&[(PHY_BOX, [0.0; 3], true)], PHY_MASK_ITEMS, [0.5, 0.5, 0.005]);
    for corpse in [false, true] {
        let ground = Ground::empty();
        let parsed = ParsedModel::parse(&phy, &[], corpse).unwrap();
        ground
            .add_placeable_parsed(7, &parsed, [0.0; 3], Quat::IDENTITY.to_array(), true, false)
            .unwrap();
        let pick = |z| {
            ground
                .cursor_hits([-2.0, 0.0, z], Vec3::X.to_array())
                .first()
                .and_then(|hit| hit.1)
        };
        assert_eq!(pick(0.0), Some(7));
        assert_eq!(pick(0.2), corpse.then_some(7));
        assert_eq!(pick(0.35), corpse.then_some(7));
        assert_eq!(pick(0.4), None);
    }
}
