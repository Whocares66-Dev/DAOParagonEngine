use super::*;
use crate::scripting::Draws;
use crate::world::doors::PlaceableRest;
use paragon_core::world::state::object_table::ObjectId;

#[test]
fn kinematic_bindings_follow_late_props_renamed_nodes_and_replaced_scenes() {
    const OWNER: u32 = 7;
    const PROP: u32 = 0;
    fn register(ground: &Ground) {
        ground.0.props.lock().unwrap().insert(
            PROP,
            Prop {
                owner: OWNER,
                blocks_sight: false,
                placed: Affine3A::IDENTITY,
                shapes: vec![PropShape {
                    follows: Some("doorlow".to_owned()),
                    node: Affine3A::IDENTITY,
                    local: Affine3A::IDENTITY,
                    kind: PropShapeKind::Box {
                        half_extents: Vec3::ONE,
                        box_index: 0,
                    },
                    own: 4,
                    velocity: Vec3::ZERO,
                }],
                written: None,
                on: true,
                kinematic: Some(Arc::new([KinematicNode {
                    actor: "DoorLow".to_owned(),
                    key: "doorlow".to_owned(),
                }])),
            },
        );
    }
    fn offset(ground: &Ground) -> Vec3 {
        ground.0.props.lock().unwrap()[&PROP].shapes[0].node.translation.into()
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
