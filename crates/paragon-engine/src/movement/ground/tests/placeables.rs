use super::*;

/// #242: Ostagar's tower gates use a door's state controller but are not doors (BaseType 5); a door (appearance 94,
/// `bhm700ip_sidedoor`'s, COLLISION.md section 2) is one.
#[test]
fn the_tower_gates_are_not_doors() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let is_door = |appearance| {
        paragon_data::placeable_types::base_type(&install, appearance)
            == Some(paragon_core::world::objects::door::DOOR_BASE_TYPE)
    };
    assert!(!is_door(220), "the closed gate");
    assert!(!is_door(219), "the open gate");
    assert!(is_door(94), "a side door");
}

/// #256: an invisible area exit (`PLC_invisowide_01_0`: no mesh, a `.phy` box with Placeables and Nonwalkable,
/// 0x81000004) is met by the cursor's ray and gives its owner; as a door whose state does not block (mask 1, Items)
/// it is still met by the cursor and no longer by sight's or the walkers' masks; inactive, by nothing.
#[test]
fn the_cursor_meets_a_shape_with_nothing_drawn() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let (phy, mmh) = model_shapes(&install, "plc_invisowide_01_0").expect("the exit's shapes");
    let g = scene(&[]);
    let prop = add(&g, 7, &phy, &mmh, [10.0, 0.0, 0.0], true);
    // From 10 m off, level with the box's middle (1.7 m up), toward it.
    let (eye, along) = ([0.0, 0.0, 1.7], [1.0, 0.0, 0.0]);
    let first = |g: &Ground| g.cursor_hits(eye, along).first().map(|(h, o)| (h.bits0, *o));
    let sweep = || {
        g.0.collision
            .read()
            .unwrap()
            .sweep_first(eye, 0.1, 0.25, [20.0, 0.0, 0.0], SIGHT_MASK, &[])
    };
    let sdk_end = || {
        g.0.collision
            .write()
            .unwrap()
            .move_controller(
                paragon_assets::ControllerMove {
                    centre: eye,
                    radius: 0.25,
                    height: 0.1,
                    motion: [20.0, 0.0, 0.0],
                    step_offset: 0.0,
                    contact_offset: 0.1,
                    slope_limit: controller::SLOPE_LIMIT,
                    min_distance: controller::MIN_DIST,
                    elapsed: 1.0 / 30.0,
                    mask: SIGHT_MASK,
                },
                &[],
            )
            .expect("SDK controller")
            .centre[0]
    };
    assert_eq!(first(&g), Some((0x8100_0004, Some(7))));
    assert!(sweep().is_some(), "the closed leaf blocks PhysX sweeps");
    assert!(sdk_end() < 10.0, "closed leaf blocks the SDK controller");
    let set = |shapes| g.apply_shapes(prop, shapes, Some(&(phy.clone(), mmh.clone())));
    set(Shapes::Door { blocks: false });
    assert!(sweep().is_none(), "the open door's mask filters PhysX candidates");
    assert!(sdk_end() > 19.9, "opening invalidates the SDK controller scene");
    assert_eq!(first(&g), Some((1, Some(7))));
    assert!(g.ray_clear(eye, [20.0, 0.0, 1.7], SIGHT_MASK));
    assert!(g.segment_hit_distance(eye, [20.0, 0.0, 1.7]).is_none());
    set(Shapes::Door { blocks: true });
    assert!(
        sweep().is_some(),
        "restoring the mask restores collision without rebuilding the SDK index"
    );
    assert_eq!(first(&g), Some((0x8100_0004, Some(7))));
    assert!(!g.ray_clear(eye, [20.0, 0.0, 1.7], SIGHT_MASK));
    assert!(sdk_end() < 10.0, "closing restores SDK controller collision");
    set(Shapes::Off);
    assert!(sweep().is_none(), "inactive props are absent from every query");
    assert!(sdk_end() > 19.9, "disabled props are absent from the SDK scene");
    assert_eq!(first(&g), None);
}

/// `CCArea::IsSegmentClear` (0x0067C530) and `LineOfSight` (0x0067C3F0) in a level with no static physics: the
/// area's scene (`CreateScene` 0x0040AE60 at 0x006892AE) holds the placeables' shapes alone (`LoadEnvStatPhys`
/// 0x00822B10 returns at 0x00822B4E, 0x00822B79), so the 0x24 ray is blocked by a placeable there and by nothing
/// else.
#[test]
fn a_level_with_no_static_physics_is_seen_through_but_for_its_placeables() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let sight = Ground::scene_with_collision_arl(&install, "brc201d", true, None, None);
    assert!(!sight.is_static_physics_loaded(), "brc201d has no static physics");
    let (eye, beyond) = ([0.0, 0.0, 1.7], [20.0, 0.0, 1.7]);
    assert!(
        sight.line_of_sight(eye, beyond) && sight.ray_clear(eye, beyond, SIGHT_MASK),
        "nothing in the way"
    );
    let (phy, mmh) = model_shapes(&install, "plc_invisowide_01_0").expect("the exit's shapes");
    add(&sight, 7, &phy, &mmh, [10.0, 0.0, 0.0], true);
    assert!(
        !sight.ray_clear(eye, beyond, SIGHT_MASK),
        "the eye-to-eye ray stops at the placeable"
    );
    assert!(!sight.line_of_sight(eye, beyond), "and so does the line of sight");
}

/// #281: a door's leaf shape is in the frame of its leaf node (`DoorLow`, moved by its own translation in the
/// `.mmh`): the Dust Town house door (`PLC_DoorLgDwf_03_0`, the shape at 1 in a node at -1) spans its place, as the
/// running game's cursor meets it, not one side of it as the `.phy` alone puts it.
#[test]
fn a_door_leaf_is_taken_in_its_nodes_frame() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let (phy, mmh) = model_shapes(&install, "plc_doorlgdwf_03_0").expect("the door's shapes");
    let meets = |mmh: &[u8], x: f32| {
        let g = scene(&[]);
        add(&g, 7, &phy, mmh, [0.0, 0.0, 0.0], true);
        g.cursor_hits([x, -3.0, 1.5], [0.0, 1.0, 0.0]).first().map(|(_, o)| *o) == Some(Some(7))
    };
    // With the hierarchy: across the place, both sides of it.
    assert!(meets(&mmh, -0.7) && meets(&mmh, 0.0) && meets(&mmh, 0.7));
    // The file's own position alone puts the leaf on the +x side only.
    assert!(!meets(&[], -0.7) && meets(&[], 0.7));
}

/// `PhysicsObject::FindActorByLooseName` (0x008398F0) binds a model node to the kinematic actor of the same name as
/// the files give both, letter case and all: the drawn "DoorLow" moves the actor the `.phy` names "DoorLow", sent
/// to the scene under that name; a name the files do not share binds nothing. #580: matched against a lower-case
/// key, no node with a capital was bound and no door's leaf followed its node.
#[test]
fn a_drawn_node_binds_the_kinematic_actor_of_its_files_name() {
    let actors = [KinematicNode {
        actor: "DoorLow".to_owned(),
    }];
    assert_eq!(bound_actor("DoorLow", &actors), Some("DoorLow"));
    assert_eq!(
        bound_actor("doorlow", &actors),
        None,
        "the names are compared as they are"
    );
    assert_eq!(bound_actor("DoorHigh", &actors), None);
    let numbered = [KinematicNode {
        actor: "Leaf2.0".to_owned(),
    }];
    assert_eq!(
        bound_actor("Leaf1.0", &numbered),
        Some("Leaf2.0"),
        "0x008399BA's loose digit"
    );
}

/// The kitchen door's one shape, `CollisionBox01`, hangs under its leaf node `DoorLow` in a kinematic cobj
/// (`MMHNodeCollisionObjType` 1): the scene keeps the node by the `.phy`'s name, which the drawn model's node
/// binds to.
#[test]
fn the_kitchen_doors_leaf_is_kept_by_its_files_node_name() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let (phy, mmh) = model_shapes(&install, "plc_lrgferdrb_01_0").expect("the door's shapes");
    let g = scene(&[]);
    let prop = add(&g, 7, &phy, &mmh, [0.0; 3], true);
    let leaf = KinematicNode {
        actor: "DoorLow".to_owned(),
    };
    assert_eq!(g.kinematic_nodes(prop), [leaf]);
    assert_eq!(bound_actor("DoorLow", &g.kinematic_nodes(prop)), Some("DoorLow"));
}

/// #580: the estate's kitchen door, a door to the tables (placeable_types' BaseType 1) whose byte the world was not
/// given, holds a capsule walked at its doorway shut (state 0, Closed_Unlocked: `SetCollisionBlocking` 0x0074D350
/// writes the object's own mask) and lets it through opened (state 2, Open: mask 1, Items, out of the walkers'
/// 0x02011134), its leaf where its node rests either way. The walk is the stuck one's: along y -7.941 from the hall
/// toward the kitchen, the leaf's plane at x 2.006, where the hero was held at x 2.470 (its radius 0.35 and the
/// contact offset 0.1 off the leaf's face).
#[test]
fn the_kitchen_door_opened_lets_the_walker_through_its_doorway() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let (area, door, appearance) = kitchen_door(&install);
    let mut w = World::default();
    let (id, facing) = add_kitchen_door(&mut w, &door, appearance, OBJECT_INVALID);
    let model = model_shapes(&install, "plc_lrgferdrb_01_0").expect("the door's shapes");
    let mut walk = |state: i32| {
        w.placeable_mut(id).unwrap().load(state);
        let data = InstallData::new(&install, None);
        let shapes = shapes_now(&w, &data, id, appearance).expect("its shapes");
        let ground = Ground::read(&install, &area.layout);
        let turn = Quat::from_rotation_z(facing.to_radians()).to_array();
        let prop = ground
            .add_placeable(
                id,
                &model.0,
                &model.1,
                door.at.to_array(),
                turn,
                shapes.in_scene(),
                true,
            )
            .expect("the door's prop");
        ground.apply_shapes(prop, shapes, Some(&model));
        (shapes, kitchen_walk(&ground, door.at.z + 1.0))
    };
    let (shapes, x) = walk(DOOR_SHUT);
    assert_eq!(shapes, Shapes::Door { blocks: true });
    assert!(x > LEAF_X, "the shut leaf holds the walker in the hall: x {x}");
    let (shapes, x) = walk(DOOR_OPEN);
    assert_eq!(shapes, Shapes::Door { blocks: false });
    assert!(
        x < TO_X + ARRIVED,
        "the opened door lets the walker into the kitchen: x {x}"
    );
}

/// #580, the running game's state: [`placeable_shapes`] puts each placeable in the area's scene once, and a scene
/// that is the same one again keeps its props. The root motion's step took the scene through a scope over the
/// resource, which put it back as a resource added again, and the system, taking that for a new scene, put every
/// placeable in again as a prop of its own, the old ones staying: the kitchen door, shut then, kept a shut copy
/// across its doorway after it opened, and the walker was held there. Here the scene is scoped so between the shut
/// door's frame and the opened one's: one prop of the door, and the walker goes through.
#[test]
fn a_scene_scoped_again_keeps_one_prop_a_placeable_and_the_opened_door_lets_the_walker_through() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let (area, door, appearance) = kitchen_door(&install);
    let mut w = World::default();
    let hero_area = w.place(w.hero()).map_or(OBJECT_INVALID, |h| h.area);
    let (id, _) = add_kitchen_door(&mut w, &door, appearance, hero_area);
    w.placeable_mut(id).unwrap().load(DOOR_SHUT);
    let mut app = App::new();
    app.insert_resource(crate::world::level::Install(install.clone()))
        .insert_resource(Ground::read(&install, &area.layout));
    crate::scripting::rules::rules_into(app.world_mut(), w);
    app.world_mut()
        .run_system_cached(placeable_shapes)
        .expect("the shut door's frame");
    // As root_motion's step took the scene: out of the world and back, a resource added again.
    app.world_mut().resource_scope(|_, _: Mut<Ground>| {});
    crate::scripting::rules::rules_mut(app.world_mut())
        .placeable_mut(id)
        .unwrap()
        .load(DOOR_OPEN);
    app.world_mut()
        .run_system_cached(placeable_shapes)
        .expect("the opened door's frame");
    let ground = app.world().resource::<Ground>().clone();
    let props = ground
        .0
        .props
        .lock()
        .unwrap()
        .values()
        .filter(|p| p.owner == id)
        .count();
    assert_eq!(props, 1, "the door is one prop of the scene");
    let x = kitchen_walk(&ground, door.at.z + 1.0);
    assert!(
        x < TO_X + ARRIVED,
        "the opened door lets the walker into the kitchen: x {x}"
    );
}

/// When a door already in the scene opens after the frame's placeable shapes were put in, the shapes written ahead of
/// the next world pass shall let a walker through, with no second prop made of the door and before the system after
/// the pass has run again; and when it shuts again, shall hold the walker. [CCPlaceable::SetState's
/// UpdateDoorCollision 0x0074E850 -> SetCollisionBlocking 0x0074D350, inside the change of the state]
#[test]
fn a_door_opened_after_the_frames_shapes_lets_the_walker_through_ahead_of_the_next_world_pass() {
    use super::super::placeables::placeable_blocking;
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let (area, door, appearance) = kitchen_door(&install);
    let mut w = World::default();
    let hero_area = w.place(w.hero()).map_or(OBJECT_INVALID, |h| h.area);
    let (id, _) = add_kitchen_door(&mut w, &door, appearance, hero_area);
    w.placeable_mut(id).unwrap().load(DOOR_SHUT);
    let mut app = App::new();
    app.insert_resource(crate::world::level::Install(install.clone()))
        .insert_resource(Ground::read(&install, &area.layout));
    crate::scripting::rules::rules_into(app.world_mut(), w);
    let load = |app: &mut App, state: i32| {
        crate::scripting::rules::rules_mut(app.world_mut())
            .placeable_mut(id)
            .unwrap()
            .load(state);
    };
    // The frame the door is put in the scene, shut, and the first run of the system ahead of the pass.
    app.world_mut()
        .run_system_cached(placeable_shapes)
        .expect("the shut door's frame");
    app.world_mut()
        .run_system_cached(placeable_blocking)
        .expect("the shut door's next frame");
    let ground = app.world().resource::<Ground>().clone();
    assert!(
        kitchen_walk(&ground, door.at.z + 1.0) > LEAF_X,
        "the shut leaf holds the walker in the hall"
    );
    for (state, through) in [(DOOR_OPEN, true), (DOOR_SHUT, false)] {
        load(&mut app, state);
        app.world_mut()
            .run_system_cached(placeable_blocking)
            .expect("the frame after the change");
        let x = kitchen_walk(&ground, door.at.z + 1.0);
        assert_eq!(x < TO_X + ARRIVED, through, "state {state}: x {x}");
        let props = ground.0.props.lock().unwrap();
        assert_eq!(
            props.values().filter(|p| p.owner == id).count(),
            1,
            "one prop of the door"
        );
    }
}

/// `PhysicsObject::CreateTriggerShapes` 0x00839140: every actor of the object (the array at +0xC..+0x10, the loop
/// 0x00839160..0x00839193) has its trigger twins made, the second actor's box as much as the first's.
#[test]
fn physics_object_create_trigger_shapes_gives_every_actor_its_triggers() {
    let boxes = [[0.0, 0.0, 0.0], [0.0, 5.0, 0.0]];
    let x = HALF_EXTENT + CAPSULE.radius + 0.1;
    assert_eq!(triggers_met(&boxes, [x, 0.0, 0.0]), [(OWNER, 0)].into());
    assert_eq!(triggers_met(&boxes, [x, 5.0, 0.0]), [(OWNER, 1)].into());
    let three = [[0.0, 0.0, 0.0], [0.0, 5.0, 0.0], [0.0, 10.0, 0.0]];
    assert_eq!(triggers_met(&three, [x, 10.0, 0.0]), [(OWNER, 2)].into());
}

/// 0x00839140: each actor is given the one margin its caller passed (pushed again for every call, 0x0083917F), the
/// 0.2 of `CCPlaceable::AddToScene` (0x0074F7A0): a creature just past a box but inside the grown box meets it, one
/// past the grown box does not, for the second actor as for the first.
#[test]
fn physics_object_create_trigger_shapes_grows_every_actors_boxes_by_the_margin() {
    let boxes = [[0.0, 0.0, 0.0], [0.0, 5.0, 0.0]];
    let touch = HALF_EXTENT + CAPSULE.radius;
    for (y, shape) in [(0.0, 0), (5.0, 1)] {
        assert_eq!(
            triggers_met(&boxes, [touch + TRIGGER_MARGIN - 0.05, y, 0.0]),
            [(OWNER, shape)].into(),
            "inside the grown box of actor {shape}"
        );
        assert!(
            triggers_met(&boxes, [touch + TRIGGER_MARGIN + 0.05, y, 0.0]).is_empty(),
            "past the grown box of actor {shape}"
        );
    }
}

/// `CCPlaceable::AddToScene` (0x0074F7A0) makes the trigger twins only where the placeable_types row's
/// EnableCollisionEvent is not 0 (the JZ at 0x0074F82E skips CALL 0x0074F841): a creature inside the grown box of a
/// placeable without the event meets no trigger, and meets it with the event.
#[test]
fn add_to_scene_0x0074f7a0_makes_trigger_twins_only_with_the_collision_event() {
    let g = boxes_at(&[(OWNER, [0.0; 3])]);
    let feet = [HALF_EXTENT + CAPSULE.radius + 0.1, 0.0, 0.0];
    assert!(twin_overlaps(&g, feet, |_| false).is_empty());
    assert_eq!(twin_overlaps(&g, feet, |owner| owner == OWNER), [(OWNER, 0)].into());
}

#[test]
fn placeable_contacts_into_reuses_storage_and_replaces_previous_hits() {
    let g = boxes_at(&[(OWNER, [0.0; 3]), (OWNER, [0.0; 3])]);
    let mut hits = Vec::with_capacity(4);
    let mut swept = Vec::with_capacity(4);
    let storage = hits.as_ptr();
    g.placeable_contacts_into(CAPSULE, [0.0; 3], [0.0; 3], |_| true, |_| false, &mut hits, &mut swept);
    assert_eq!(hits.len(), 2);
    assert!(
        hits.iter()
            .all(|c| c.owner == OWNER && c.shape == PlaceableShape::Own(0))
    );
    assert_eq!(own_overlaps(&g, [0.0; 3], |_| true), [(OWNER, 0)].into());

    g.placeable_contacts_into(CAPSULE, [0.0; 3], [0.0; 3], |_| false, |_| false, &mut hits, &mut swept);
    assert!(hits.is_empty());
    assert_eq!(hits.as_ptr(), storage);
}

/// 0x00839140: an object with no actor (the count 0 at 0x0083914C, or an empty array) makes no trigger: the
/// placeable has no shapes and a creature where a box would be meets nothing.
#[test]
fn physics_object_create_trigger_shapes_of_no_actors_makes_no_trigger() {
    let g = scene(&[]);
    assert!(
        g.add_placeable(
            OWNER,
            &phy_of_actors(&[]),
            &[],
            [0.0; 3],
            [0.0, 0.0, 0.0, 1.0],
            true,
            false
        )
        .is_none()
    );
    assert!(own_overlaps(&g, [0.0; 3], |_| true).is_empty());
}

/// `CCPlaceable::SetCollisionBlocking` (0x0074D350) -> `PhysicsObject::SetGroupsMask` (0x008398A0) ->
/// `PhysicsActor::SetGroupsMask` (0x0081E5F0) writes its mask over every shape of the placeable's NxActors, the 0.2
/// m trigger twins of `CreateTriggerShapes` (0x00820120) among them, and the report's halves both need the
/// Placeables bit (0x007E96B0: `c & 4`, `flags & 4`): a door that blocks is met by its twins and its boxes, an open
/// one (Items alone) and a removed dead placeable by neither, a placeable out of the scene by neither, and one over
/// which nothing is written by each box's own mask.
#[test]
fn set_collision_blocking_0x0074d350_writes_the_twins_mask_too() {
    let g = scene(&[]);
    let phy = phy_of_actors(&[[0.0; 3]]);
    let prop = add(&g, OWNER, &phy, &[], [0.0; 3], false);
    let in_twin = [HALF_EXTENT + CAPSULE.radius + 0.1, 0.0, 0.0];
    let in_box = [HALF_EXTENT + CAPSULE.radius - 0.1, 0.0, 0.0];
    let met = |g: &Ground| {
        (
            !twin_overlaps(g, in_twin, |_| true).is_empty(),
            !own_overlaps(g, in_box, |_| true).is_empty(),
        )
    };
    assert_eq!(met(&g), (true, true), "as made, each shape its own");
    let model = (phy, Vec::new());
    #[rustfmt::skip]
    let steps = [(Shapes::Door { blocks: true }, (true, true)), (Shapes::Door { blocks: false }, (false, false)), (Shapes::Door { blocks: true }, (true, true)), (Shapes::Dead, (false, false)), (Shapes::Own, (true, true)), (Shapes::Off, (false, false))];
    for (shapes, wanted) in steps {
        g.apply_shapes(prop, shapes, Some(&model));
        assert_eq!(met(&g), wanted, "{shapes:?}");
    }
}

/// 0x0074D350 writes a blocking door's own mask, its physics object's (+0x6D8, the OR of an actor's shapes'), over
/// every shape: a box of the door whose own mask lacks the Placeables bit has a twin that triggers while the door
/// blocks, and none while each shape keeps its own.
#[test]
fn a_blocking_doors_mask_gives_every_box_the_placeables_bit() {
    let g = scene(&[]);
    let phy = phy_of_shapes(&[(PHY_BOX, [0.0; 3], true), (PHY_BOX, [0.0, 5.0, 0.0], false)]);
    let prop = add(&g, OWNER, &phy, &[], [0.0; 3], false);
    let at_second = [HALF_EXTENT + CAPSULE.radius + 0.1, 5.0, 0.0];
    assert!(twin_overlaps(&g, at_second, |_| true).is_empty());
    g.apply_shapes(prop, Shapes::Door { blocks: true }, Some(&(phy, Vec::new())));
    assert_eq!(twin_overlaps(&g, at_second, |_| true), [(OWNER, 1)].into());
}

/// A box's actor is posed by its `.mmh` node's place in the model, its parents' turns and translations composed
/// from the top down (`paragon_formats::collision::shapes_of_with_model`): a child a metre along its parent's x, under
/// a parent turned a right angle about z and standing at (0, 0, 2), is at (0, 1, 2).
#[test]
fn a_boxs_node_frame_composes_its_parents_from_the_top() {
    use paragon_formats::collision::{Pose, apply, shapes_of_with_model};
    use paragon_formats::model::{Hierarchy, Node};
    let model = Hierarchy {
        nodes: vec![
            Node {
                name: "Top".into(),
                translation: [0.0, 0.0, 2.0],
                rotation: Quat::from_rotation_z(std::f32::consts::FRAC_PI_2).to_array(),
                ..Node::default()
            },
            Node {
                name: "Leaf".into(),
                parent: Some(0),
                translation: [1.0, 0.0, 0.0],
                ..Node::default()
            },
        ],
        ..Hierarchy::default()
    };
    let phy = phy_of_actors(&[[0.0; 3]]);
    let file = paragon_formats::gff4::File::parse(&phy).unwrap();
    let shapes = shapes_of_with_model(&file, &model);
    assert_eq!(shapes[0].frame, Pose::default(), "unknown node keeps identity frame");
    // Verify composition via Pose directly through shapes_of_with_model on a hierarchy matching the node name.
    let mut named_model = model;
    named_model.nodes[1].name = shapes[0].node.clone();
    let posed = shapes_of_with_model(&file, &named_model);
    let at = Vec3::from_array(apply(posed[0].frame, [0.0; 3]));
    assert!(at.distance(Vec3::new(0.0, 1.0, 2.0)) < 1e-5, "{at}");
}

/// #256's exit (`plc_invisowide_01_0`, one box of 0x81000004, met level with its middle 1.7 m up at its place): a
/// creature standing in it is met by its trigger twin and its box while the box keeps its own mask or a blocking
/// door's, and by neither as an open door's (Items) or out of the scene, as `SetGroupsMask` (0x0081E5F0) leaves the
/// twin's mask.
#[test]
fn an_open_exits_twin_springs_nothing() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let model = model_shapes(&install, "plc_invisowide_01_0").expect("the exit's shapes");
    let g = scene(&[]);
    let prop = add(&g, 7, &model.0, &model.1, [10.0, 0.0, 0.0], true);
    let feet = [10.0, 0.0, 1.7 - CAPSULE.above];
    let met = |g: &Ground| {
        [
            twin_overlaps(g, feet, |_| true) == [(7, 0)].into(),
            own_overlaps(g, feet, |_| true) == [(7, 0)].into(),
        ]
    };
    assert_eq!(met(&g), [true; 2], "its own mask has the Placeables bit");
    for (shapes, wanted) in [
        (Shapes::Door { blocks: true }, true),
        (Shapes::Door { blocks: false }, false),
        (Shapes::Off, false),
    ] {
        g.apply_shapes(prop, shapes, Some(&model));
        assert_eq!(met(&g), [wanted; 2], "{shapes:?}");
    }
}

/// `MakeTriggerBoxShapeDesc` (0x0081C9B0) gives no descriptor for a shape that is not a box (0x0081C9D4), so
/// `CreateTriggerShapes` (0x008201F7) makes no twin of a sphere, and the box after it still gets its own, numbered
/// among the boxes.
#[test]
fn create_trigger_shapes_0x00820120_makes_no_twin_of_a_sphere() {
    let g = scene(&[]);
    let phy = phy_of_shapes(&[(PHY_SPHERE, [0.0; 3], true), (PHY_BOX, [10.0, 0.0, 0.0], true)]);
    add(&g, OWNER, &phy, &[], [0.0; 3], false);
    assert!(twin_overlaps(&g, [0.0; 3], |_| true).is_empty());
    assert_eq!(twin_overlaps(&g, [10.0, 0.0, 0.0], |_| true), [(OWNER, 0)].into());
}

/// `MakeTriggerBoxShapeDesc` copies the box's local pose (0x0081CB11-0x0081CB30) and `CreateTriggerShapes` makes
/// the twin in the box's own actor (0x00820263-0x0082026D): the placeable's place and turn carry it, its box 5 m
/// along the model's x standing 5 m along y under a quarter turn about z, and nowhere the model alone would put it;
/// a second placeable's twin is its own (`SetShapeOwner` 0x0081C880 from the box's, 0x00820289).
#[test]
fn create_trigger_shapes_0x00820120_puts_the_twin_at_its_box_in_the_placeable() {
    let g = scene(&[]);
    let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2).to_array();
    g.add_placeable(
        OWNER,
        &phy_of_actors(&[[5.0, 0.0, 0.0]]),
        &[],
        [0.0, 0.0, 3.0],
        quarter,
        true,
        false,
    )
    .expect("a prop");
    add(&g, OWNER + 1, &phy_of_actors(&[[0.0; 3]]), &[], [20.0, 0.0, 0.0], false);
    let met = |feet: [f32; 3]| twin_overlaps(&g, feet, |_| true);
    let above = |x: f32, y: f32, z: f32| [x, y, z - CAPSULE.above];
    assert_eq!(met(above(0.0, 5.0, 3.0)), [(OWNER, 0)].into());
    assert!(
        met(above(5.0, 0.0, 3.0)).is_empty(),
        "not where the model alone puts it"
    );
    assert!(met(above(0.0, 5.0, 0.0)).is_empty(), "nor below the placeable's place");
    assert_eq!(met(above(20.0, 0.0, 0.0)), [(OWNER + 1, 0)].into());
}

/// Moving a registered prop via [`Ground::set_prop_pose`] moves both its native ray/sweep collider and its cached
/// world pose + AABB used by [`Ground::placeable_contacts_into`].
#[test]
fn set_prop_pose_moves_collider_and_cached_trigger_aabb() {
    let g = scene(&[]);
    let phy = phy_of_actors(&[[0.0; 3]]);
    let prop = add(&g, OWNER, &phy, &[], [0.0; 3], true);
    assert_eq!(twin_overlaps(&g, [0.0; 3], |_| true), [(OWNER, 0)].into());
    assert!(twin_overlaps(&g, [15.0, 0.0, 0.0], |_| true).is_empty());

    g.set_prop_pose(prop, [15.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]);
    assert!(twin_overlaps(&g, [0.0; 3], |_| true).is_empty(), "old position cleared");
    assert_eq!(
        twin_overlaps(&g, [15.0, 0.0, 0.0], |_| true),
        [(OWNER, 0)].into(),
        "new position overlaps"
    );
    // Sight ray at old position passes; sight ray through new position is blocked.
    assert!(g.line_of_sight([0.0, -5.0, 0.0], [0.0, 5.0, 0.0]));
    assert!(!g.line_of_sight([15.0, -5.0, 0.0], [15.0, 5.0, 0.0]));
}

/// Every body bag whose corpse decays must register its corpse model's picking shapes in `Ground`, not only the first
/// bag to populate the shared `physics` model cache for that appearance.
#[test]
fn subsequent_decayed_body_bags_of_same_appearance_register_picking_shapes() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let mut w = World::default();
    let hero_area = w.place(w.hero()).map_or(OBJECT_INVALID, |h| h.area);
    let spawn_bag = |w: &mut World, pos: CoreVec3| {
        let id = w.add(
            ObjectType::Placeable,
            "gen_ip_bodybag",
            "gen_ip_bodybag",
            hero_area,
            pos,
        );
        w.model_state_mut(id).unwrap().appearance = 16;
        let bag = w.placeable_mut(id).unwrap();
        bag.container.is_body_bag = 1;
        bag.container.body_bag_appearance = 0;
        id
    };
    let first_at = CoreVec3::new(0.0, 0.0, 0.0);
    let second_at = CoreVec3::new(6.0, 0.0, 0.0);
    let bag_a = spawn_bag(&mut w, first_at);
    let bag_b = spawn_bag(&mut w, second_at);

    let mut app = App::new();
    app.insert_resource(crate::world::level::Install(install))
        .insert_resource(scene(&[]));
    crate::scripting::rules::rules_into(app.world_mut(), w);

    // Frame 1: both fresh body bags have no placeable model yet.
    app.world_mut()
        .run_system_cached(placeable_shapes)
        .expect("fresh body bags frame");
    let prop_owners = |world: &bevy::prelude::World| -> Vec<u32> {
        let ground = world.resource::<Ground>();
        let mut owners: Vec<u32> = ground.0.props.lock().unwrap().values().map(|p| p.owner).collect();
        owners.sort_unstable();
        owners
    };
    assert!(prop_owners(app.world()).is_empty(), "fresh bags have no shapes");

    // Frame 2: first corpse decays -> loads and caches the corpse model's `.phy`.
    {
        let rules = crate::scripting::rules::rules_mut(app.world_mut());
        let bag = rules.placeable_mut(bag_a).unwrap();
        bag.container.is_body_bag = 0;
        bag.container.body_bag_appearance = 1;
    }
    app.world_mut()
        .run_system_cached(placeable_shapes)
        .expect("first decayed bag frame");
    assert_eq!(prop_owners(app.world()), vec![bag_a]);

    // Frame 3: second corpse of the same appearance decays -> must also register its `.phy` shapes.
    {
        let rules = crate::scripting::rules::rules_mut(app.world_mut());
        let bag = rules.placeable_mut(bag_b).unwrap();
        bag.container.is_body_bag = 0;
        bag.container.body_bag_appearance = 1;
    }
    app.world_mut()
        .run_system_cached(placeable_shapes)
        .expect("second decayed bag frame");
    assert_eq!(prop_owners(app.world()), vec![bag_a, bag_b]);

    // Cursor rays downward onto both decayed corpses meet each owner.
    let ground = app.world().resource::<Ground>();
    for (id, pos) in [(bag_a, first_at), (bag_b, second_at)] {
        let hit = ground
            .cursor_hits([pos.x, pos.y, 5.0], [0.0, 0.0, -1.0])
            .into_iter()
            .find_map(|(_, owner)| owner);
        assert_eq!(hit, Some(id), "cursor must pick decayed bag {id}");
    }
}

#[test]
fn rotated_trigger_twin_bounds_include_expanded_corners() {
    let g = Ground::empty();
    let turn = Quat::from_rotation_z(std::f32::consts::FRAC_PI_4).to_array();
    let centre = [0.0, 0.0, 0.8];
    let prop = g
        .add_placeable(OWNER, &phy_of_actors(&[[0.0; 3]]), &[], centre, turn, true, false)
        .unwrap();
    let feet = [1.25, 0.0, 0.0];
    let contacts = || {
        assert!(own_overlaps(&g, feet, |_| true).is_empty());
        twin_overlaps(&g, feet, |_| true)
    };
    let added = contacts();
    g.set_prop_pose(prop, centre, Quat::IDENTITY.to_array());
    assert!(contacts().is_empty());
    g.set_prop_pose(prop, centre, turn);
    assert_eq!(
        [added, contacts()],
        [HashSet::from([(OWNER, 0)]), HashSet::from([(OWNER, 0)])]
    );
}
