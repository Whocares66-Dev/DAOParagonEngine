//! The models' places: each drawing made from its object's place (the rules' position, one way), and what the models'
//! poses hand the rules (their named nodes, marked as they are named).

use crate::scripting::objects::Drawings;
use crate::scripting::{Draws, rules};
use crate::vector::ToCore;
use crate::vector::ToGlam;
use bevy::ecs::system::{SystemParam, SystemState};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::world::state::movement_controller::Placed;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::object::{Object, ObjectType};

/// Each drawing put where the rules have its object, as they move it (#532, plan-boundary step B6): at its place,
/// turned to the yaw of its orientation vector, read from `Changed<Place>`, so an object nobody moved leaves its
/// drawing alone. One way: nothing drawn is read back into the rules. The position is the rules' (+0x120, written by
/// the movement controller's update, `CCCreature::UpdateMovement` 0x006BB890, and by every rule that places), and the
/// drawing is the model's (`CCObject::OnPositionChanged` and `OnOrientationChanged` 0x006955C0 hand the model the place
/// and the yaw of +0x130). A creature a cut is playing keeps the place the cut gives its model (0x007CF450 sets the
/// model's, not the object's +0x120; DAOLib dev/CUTSCENES.md, "The actors"), unless a script places it
/// ([`teleport_drawings`]).
///
/// Run where the rules' places are written by the movement, so that a reader of a drawing finds it where its object
/// stands in the frame: in the client pass after the movement controller and the root motion (the tilt and the look-at
/// read the drawing next, `AIUpdate` 0x006BD4D0), at the head of a creature's turn (a place a script set before its
/// command step, #417), and after the world's frame (what its rules placed since).
pub(crate) fn draw_places(
    moved: Query<(&Place, &Object, &Drawings), Changed<Place>>,
    mut drawings: Query<&mut Transform, (With<Draws>, Without<crate::conversation::cutscene::Acting>)>,
) {
    for (place, object, drawn) in &moved {
        for &drawing in drawn.collection() {
            if let Ok(at) = drawings.get_mut(drawing) {
                draw_at(at, place, object.kind);
            }
        }
    }
}

/// The drawings of each object a script placed, as the rules told it ([`Placed`]), put at its place at once, a cut's
/// actor's too, and their effects' emitters told it was a teleport (`SetPlaceTeleport` 0x00547940): no particle is born
/// along the move. Run once a frame, after the world's frame, as the telling was taken there.
pub(in crate::scripting) fn teleport_drawings(
    mut told: MessageReader<Placed>,
    table: Res<paragon_core::world::state::object_table::Objects>,
    objects: Query<(&Place, &Object, &Drawings)>,
    mut drawings: Query<&mut Transform, With<Draws>>,
    mut teleports: MessageWriter<crate::render::vfx::PlaceTeleport>,
) {
    for placed in told.read() {
        let Some((place, object, drawn)) = table.entity(placed.object).and_then(|e| objects.get(e).ok()) else {
            continue;
        };
        for &drawing in drawn.collection() {
            if let Ok(at) = drawings.get_mut(drawing) {
                teleports.write(crate::render::vfx::PlaceTeleport(drawing));
                draw_at(at, place, object.kind);
            }
        }
    }
}

/// A drawing of an object of kind `kind` put at `place`, written only where it moves: a creature's turned to the
/// bearing of its orientation vector, as the walk draws it (its tilt is its body's, creature/tilt.rs); any other's
/// given that yaw and keeping its own pitch and roll, as the model takes the yaw of +0x130 alone
/// (`AnimBase::SetFacingFromDirection` 0x00A5CBE0 with its elevation flag off, from `CCObject::OnOrientationChanged`
/// 0x006955C0). That the yaw is turned about the world's z, its pitch and roll kept as the model holds them, is
/// inferred (#169).
fn draw_at(mut at: Mut<Transform>, place: &Place, kind: ObjectType) {
    let translation = place.position.glam();
    if at.translation != translation {
        at.translation = translation;
    }
    let rotation = match kind {
        ObjectType::Creature => crate::vector::yaw_rotation(place.orientation),
        _ => {
            // The bearing of the drawing's +y now and the one its place asks.
            let ahead = at.rotation * Vec3::Y;
            let bearing = (-ahead.x).atan2(ahead.y);
            Quat::from_rotation_z(place.facing().to_radians() - bearing) * at.rotation
        }
    };
    if at.rotation != rotation {
        at.rotation = rotation;
    }
}

/// What the models' poses hand the rules each frame: each creature's movement controller's state, and the nodes the
/// rules read of a model (the crust nodes, the head, Prop01, the root node) with its turn. The places are not among
/// them: the rules' own, each drawing made from its object's ([`draw_places`]).
///
/// Exclusive: the poses are written into core's world (the app writing rules data, plan-b2c's class b'). The bodies and
/// their models' nodes are read first, then the world written.
///
/// The crust nodes, Prop01 and the root node are read as the graphics last updated them (`GetWorldTranslation`
/// 0x0055DDF0, last frame's propagation); the head as `CCCreature::GetHeight` (0x006A1A30) reads it, brought up to date
/// first (`heads`, [`crate::transforms::world_transform`]): this runs in `Update`, before the frame's propagation.
pub(in crate::scripting) fn places_to_world(
    world: &mut World,
    places: &mut SystemState<Places>,
    heads: &mut SystemState<bevy::transform::helper::TransformHelper<'static, 'static>>,
) {
    if !rules::has_rules(world) {
        return;
    }
    let (bodies, mut nodes, to_level) = {
        let Ok(Places {
            creatures,
            ids,
            parents,
            hooks,
            named,
            roots,
            ..
        }) = places.get_mut(world)
        else {
            return;
        };
        let to_level = roots
            .single()
            .map_or(bevy::math::Affine3A::IDENTITY, |r| r.affine().inverse());
        // The nodes read below, each given to the object whose model holds it: from the nodes up, not down every node
        // of every model each frame (#333).
        let mut nodes: HashMap<Entity, ModelPlaces> = HashMap::default();
        let owner = |node: Entity| {
            std::iter::successors(Some(node), |e| parents.get(*e).ok().map(ChildOf::parent))
                .find(|e| creatures.contains(*e))
        };
        for (node, hook, global) in &hooks {
            if let Some(object) = owner(node) {
                let at = to_level.transform_point3(global.translation());
                let (_, turn, _) = (to_level * global.affine()).to_scale_rotation_translation();
                nodes
                    .entry(object)
                    .or_default()
                    .crust
                    .push((i32::from(hook.0), at, turn));
            }
        }
        for (node, name, global) in &named {
            if let Some(object) = owner(node) {
                let places = nodes.entry(object).or_default();
                if matches!(name, NamedNode::Root) {
                    let (_, turn, _) = (to_level * global.affine()).to_scale_rotation_translation();
                    places
                        .root
                        .get_or_insert((to_level.transform_point3(global.translation()), turn));
                    continue;
                }
                let at = to_level.transform_point3(global.translation());
                match name {
                    NamedNode::Head => _ = places.head_node.get_or_insert(node),
                    NamedNode::Prop01 => {
                        let (_, turn, _) = (to_level * global.affine()).to_scale_rotation_translation();
                        places.prop01.get_or_insert((at, turn));
                    }
                    NamedNode::Root => continue,
                }
            }
        }
        // Each body as it stands: its drawing's place and its movement controller's state.
        let bodies: Vec<_> = creatures
            .iter()
            .filter_map(|(entity, draws, at, walker)| {
                Some((entity, ids.get(draws.0).ok()?.0, *at, walker.map(|w| w.sound_state())))
            })
            .collect();
        (bodies, nodes, to_level)
    };
    // Each head's place in the level, its transforms brought up to date (`GetHeight` 0x006A1A30 calls
    // `EnsureTransformsUpdated` before `GetWorldTranslation`): a model drawn or a creature moved this frame gives its
    // head where it stands, not at the origin or a frame behind its body.
    if let Ok(transforms) = heads.get(world) {
        for places in nodes.values_mut() {
            places.head = places
                .head_node
                .and_then(|node| crate::transforms::world_transform(&transforms, node))
                .map(|global| to_level.transform_point3(global.translation()));
        }
    }
    let w = rules::rules_mut(world);
    for (entity, id, at, walker) in bodies {
        let Some(_) = w.get(id) else { continue };
        // Its movement controller's state (+0xB20), which the enter and the leave of combat read inside a script's
        // call.
        if let Some(c) = w.creature_mut(id) {
            c.movement_state = walker.unwrap_or(0);
        }
        let ModelPlaces {
            mut crust,
            head,
            prop01,
            root,
            ..
        } = nodes.remove(&entity).unwrap_or_default();
        // What the model's pose hands the rules, for every object it poses (a placeable's crust hooks too: a projectile
        // aims at them, `GetTargetHookNode` 0x007E6F00, and a strike lands on hook 1, `CCPlaceable::GetStrikePoint`
        // 0x0074D580).
        let Some(m) = w.model_state_mut(id) else { continue };
        let c = &mut m.posed;
        c.root_node = root.map(|(at, turn)| (at.core(), turn.core()));
        // Its model's crust nodes, where the animation has them (the melee rings 1 to 9 are centred on them,
        // melee_ring.rs: the node's world place as the graphics last updated it, 0x0055DDF0), by id (each reader finds
        // a hook by its id).
        crust.sort_by_key(|(id, ..)| *id);
        c.crust_nodes = crust.iter().map(|(id, at, _)| (*id, at.core())).collect();
        // Their world rotations and the model's own, which the look-at's eye placement reads (`GetModelEyePlacement`
        // 0x006CA450).
        c.crust_turns = crust.iter().map(|(_, _, turn)| turn.core()).collect();
        c.model_turn = Some(at.rotation.core());
        // Its node `head`'s height above the model's own z (the attack's sight ends, 0x0067C750 via slot 0x1B0).
        c.head = head.map(|h| h.z - at.translation.z);
        // Its node Prop01, where an attack's arrow is held (core's `caster_hold_node`, caster hook 0).
        c.prop01 = prop01.map(|(at, turn)| (at.core(), turn.core()));
    }
}

/// What [`places_to_world`] reads of the app: the bodies, their models' nodes and the level's root.
#[derive(SystemParam)]
pub(in crate::scripting) struct Places<'w, 's> {
    creatures: Query<
        'w,
        's,
        (
            Entity,
            &'static Draws,
            &'static Transform,
            Option<&'static crate::world::level::Walker>,
        ),
    >,
    /// The ids of the objects the bodies draw.
    ids: Query<'w, 's, &'static paragon_core::world::state::object_table::ObjectId>,
    parents: Query<'w, 's, &'static ChildOf>,
    hooks: Query<
        'w,
        's,
        (
            Entity,
            &'static crate::creature::model_parts::CrustHook,
            &'static GlobalTransform,
        ),
    >,
    named: Query<'w, 's, (Entity, &'static NamedNode, &'static GlobalTransform)>,
    roots: Query<'w, 's, &'static GlobalTransform, With<crate::world::level::LevelRoot>>,
}

/// The places of an object's model's nodes that `places_to_world` gives the script world, in the level's space.
#[derive(Default)]
struct ModelPlaces {
    /// Each crust node: its id, its world place and its world rotation.
    crust: Vec<(i32, Vec3, Quat)>,
    /// The node `head`, and its place, brought up to date once the nodes are read.
    head_node: Option<Entity>,
    head: Option<Vec3>,
    /// The node Prop01: its world place and rotation, where a plain ranged attack's arrow is held and leaves from.
    prop01: Option<(Vec3, Quat)>,
    /// The node named "root": its world place and rotation, for the sync-align (`UpdateRecord` 0x007C17C0).
    root: Option<(Vec3, Quat)>,
}

/// A model node `places_to_world` reads by its name, marked as the node is made.
#[derive(Component, Clone, Copy)]
pub(crate) enum NamedNode {
    Head,
    Prop01,
    /// The node `SyncAlign::UpdateRecord` (0x007C17C0) finds by the name "root" (`Object::FindRootNodeByName`, string
    /// 0x00B21F50). The lookup is case-insensitive and goes down the children: `ObjectNode::FindNodeByName`
    /// (0x0055E280) compares with `EqualsNoCase`, from `FindRootNodeByName` (0x005426E0).
    Root,
}

/// The nodes named `head` and `Prop01` (in any case), marked once as they are named.
pub(in crate::scripting) fn mark_named_nodes(mut commands: Commands, named: Query<(Entity, &Name), Added<Name>>) {
    for (entity, name) in &named {
        let node = if name.as_str().eq_ignore_ascii_case("head") {
            NamedNode::Head
        } else if name.as_str().eq_ignore_ascii_case("Prop01") {
            NamedNode::Prop01
        } else if name
            .as_str()
            .eq_ignore_ascii_case(paragon_core::animation::sync_align::ROOT_NODE)
        {
            NamedNode::Root
        } else {
            continue;
        };
        commands.entity(entity).insert(node);
    }
}

#[cfg(test)]
mod acting_places {
    use crate::vector::ToCore;

    use super::*;

    /// An app with the rules' world and the frame's drawing of the places after the world's frame, as the script plugin
    /// has them: the teleports, the places drawn, the poses read.
    fn drawn_places() -> App {
        let mut app = App::new();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.add_message::<crate::render::vfx::PlaceTeleport>()
            .add_message::<Placed>()
            .add_systems(Update, (teleport_drawings, draw_places, places_to_world).chain());
        app
    }

    /// A creature made in an area of the rules' world at `at`, by its tag.
    fn creature(app: &mut App, tag: &str, at: Vec3) -> u32 {
        let w = rules::rules_mut(app.world_mut());
        let area = w.add(
            ObjectType::Area,
            "area",
            "area",
            w.module(),
            paragon_core::math::Vec3::ZERO,
        );
        w.add(ObjectType::Creature, tag, tag, area, at.core())
    }

    /// A creature a cut plays keeps its own place in the script world while the cut moves its drawing (0x007CF450: the
    /// cut sets the model's place, not the object's +0x120); one a script places has its drawing put there all the
    /// same; and the drawing of one no cut plays stands where its place is, not its place where its drawing is (#218).
    #[test]
    fn an_acting_creature_keeps_its_own_place() {
        let mut app = drawn_places();
        let acting = creature(&mut app, "teagan", Vec3::new(1.0, 2.0, 3.0));
        let walking = creature(&mut app, "perth", Vec3::new(1.0, 2.0, 3.0));
        let moved = Transform::from_xyz(9.0, 9.0, 0.0);
        let drawn = crate::scripting::objects::spawn_drawing(
            app.world_mut(),
            acting,
            (moved, crate::conversation::cutscene::Acting),
        );
        let walked = crate::scripting::objects::spawn_drawing(app.world_mut(), walking, moved);
        app.update();
        let place = |app: &App, o: u32| rules::rules(app.world()).place(o).unwrap().position;
        let drawing = |app: &App, e: Entity| app.world().get::<Transform>(e).unwrap().translation;
        assert_eq!(place(&app, acting), Vec3::new(1.0, 2.0, 3.0).core());
        assert_eq!(drawing(&app, drawn), Vec3::new(9.0, 9.0, 0.0), "the cut's place");
        assert_eq!(place(&app, walking), Vec3::new(1.0, 2.0, 3.0).core());
        assert_eq!(drawing(&app, walked), Vec3::new(1.0, 2.0, 3.0), "its place's");
        // A script's SetPosition on the acting creature: its place is the script's, and its drawing goes there.
        {
            let w = rules::rules_mut(app.world_mut());
            w.place_mut(acting).unwrap().position = Vec3::new(5.0, 6.0, 7.0).core();
            w.mark_placed(acting);
        }
        app.update();
        assert_eq!(place(&app, acting), Vec3::new(5.0, 6.0, 7.0).core());
        assert_eq!(drawing(&app, drawn), Vec3::new(5.0, 6.0, 7.0));
    }

    /// When a creature's movement moves it in a frame's client pass (`CCCreature::UpdateMovement` 0x006BB890 writes its
    /// +0x120 and +0x130 at once, before `World_Update`), its drawing shall stand at its new place and face its new
    /// facing for the client pass's readers after the movement (the tilt, the look-at: `UpdateBodyTilt` and
    /// `UpdateLookAt` follow it in `AIUpdate` 0x006BD4D0), in that frame.
    #[test]
    fn a_creature_walked_one_frame_is_drawn_at_its_rules_place_in_that_frame() {
        use crate::creature::root_motion::{RootMotionPlugin, RootMotionSet};
        use crate::scripting::world_pass::{ClientPass, schedule};
        /// Fixture: where the creature stood.
        const STOOD: Vec3 = Vec3::new(1.0, 2.0, 0.0);
        /// Fixture: where its step leaves it.
        const STEPPED: Vec3 = Vec3::new(1.5, 2.0, 0.0);
        /// Fixture: the facing its step turned it to, the game's degrees.
        const FACING: f32 = 90.0;
        /// Where a reader after the movement found the drawing.
        #[derive(Resource, Default)]
        struct Seen(Option<Transform>);
        let mut app = App::new();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.init_resource::<Seen>()
            .add_schedule(schedule(ClientPass))
            .add_plugins(RootMotionPlugin);
        let id = creature(&mut app, "c", STOOD);
        let drawn = crate::scripting::objects::spawn_drawing(app.world_mut(), id, Transform::from_translation(STOOD));
        let facing = paragon_core::math::Vec3::from_angle(FACING);
        app.add_systems(
            ClientPass,
            (
                // The walk's step, as it leaves the creature (`leave`).
                (move |world: &mut World| {
                    crate::movement::walk::walk_system::leave(world, drawn, Some(id), Some(STEPPED), Some(facing));
                })
                .before(RootMotionSet),
                (move |at: Query<&Transform>, mut seen: ResMut<Seen>| seen.0 = at.get(drawn).ok().copied())
                    .after(RootMotionSet),
            ),
        );
        app.world_mut().run_schedule(ClientPass);
        let seen = app.world().resource::<Seen>().0.expect("the drawing read");
        assert_eq!(seen.translation, STEPPED, "at its step");
        assert_eq!(
            seen.rotation,
            crate::vector::yaw_rotation(facing),
            "turned as its step turned it"
        );
        assert_eq!(
            rules::rules(app.world()).place(id).map(|p| p.position),
            Some(STEPPED.core()),
            "the rules' place"
        );
    }

    /// When a frame passes in which nothing moves an object, a reader of `Changed<Place>` after the frame's drawing of
    /// the places and the reading of the poses shall find its place unchanged, and its drawing shall stand
    /// as it stood: the place is the rules', and nothing drawn is written back into it.
    #[test]
    fn an_object_nobody_moved_is_not_changed() {
        /// Fixture: where the creature and the placeable stand.
        const AT: Vec3 = Vec3::new(3.0, 4.0, 0.0);
        /// The objects whose place a reader after the frame's drawing found changed, a frame at a time.
        #[derive(Resource, Default)]
        struct ChangedSeen(Vec<usize>);
        let mut app = drawn_places();
        app.init_resource::<ChangedSeen>().add_systems(
            Update,
            (|changed: Query<(), Changed<Place>>, mut seen: ResMut<ChangedSeen>| seen.0.push(changed.iter().count()))
                .after(places_to_world),
        );
        let still = creature(&mut app, "still", AT);
        let chest = {
            let w = rules::rules_mut(app.world_mut());
            let area = w.place(still).unwrap().area;
            w.add(ObjectType::Placeable, "chest", "chest", area, AT.core())
        };
        let turned = Transform::from_translation(AT).with_rotation(Quat::from_rotation_x(0.25));
        let walked = crate::scripting::objects::spawn_drawing(app.world_mut(), still, Transform::from_translation(AT));
        let drawn = crate::scripting::objects::spawn_drawing(app.world_mut(), chest, turned);
        app.update();
        let first = *app.world().get::<Transform>(walked).unwrap();
        app.update();
        let seen = &app.world().resource::<ChangedSeen>().0;
        assert_eq!(seen.last(), Some(&0), "none changed in the second frame: {seen:?}");
        assert_eq!(
            *app.world().get::<Transform>(walked).unwrap(),
            first,
            "the creature drawn as it stood"
        );
        assert_eq!(
            app.world().get::<Transform>(drawn).unwrap().translation,
            AT,
            "the placeable where it stands"
        );
    }

    /// When a script places a creature in a frame (`SetPosition` writes the object's place at once, 0x006B5EF0) before
    /// the creature's turn, the creature's command step of that frame shall begin from the script's place: the step
    /// reads the creature's place from the rules (`CommandHost::here`, scripting/commands.rs), and its drawing is put
    /// there before the step (#417: a pooled creature taken from its parking found no path from it).
    #[test]
    fn a_creature_placed_by_a_script_begins_its_command_from_that_place_in_the_same_frame() {
        use crate::scripting::world_pass::{CreatureStep, PassCreature, schedule};
        /// Fixture: where the creature is drawn before the script places it (a pooled creature's parking, #417).
        const PARKED: Vec3 = Vec3::new(65505.0, 65505.0, 0.0);
        /// Fixture: where the script puts it.
        const PUT: Vec3 = Vec3::new(4.0, 5.0, 6.0);
        /// Where the creature's step found its drawing as it began.
        #[derive(Resource, Default)]
        struct Began(Option<Vec3>);
        let mut app = App::new();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.add_message::<crate::render::vfx::PlaceTeleport>()
            .init_resource::<Began>()
            .add_schedule(schedule(CreatureStep))
            .add_systems(
                CreatureStep,
                (
                    draw_places,
                    |pass: Res<PassCreature>, at: Query<&Transform>, mut began: ResMut<Began>| {
                        began.0 = pass.entity.and_then(|e| at.get(e).ok()).map(|t| t.translation);
                    },
                )
                    .chain(),
            );
        let id = {
            let w = rules::rules_mut(app.world_mut());
            let area = w.add(
                ObjectType::Area,
                "area",
                "area",
                w.module(),
                paragon_core::math::Vec3::ZERO,
            );
            w.add(ObjectType::Creature, "c", "c", area, PARKED.core())
        };
        let drawn = crate::scripting::objects::spawn_drawing(app.world_mut(), id, Transform::from_translation(PARKED));
        // The script's SetPosition, in the frame, before the creature's turn.
        {
            let w = rules::rules_mut(app.world_mut());
            w.place_mut(id).unwrap().position = PUT.core();
            w.mark_placed(id);
        }
        app.world_mut().insert_resource(PassCreature {
            id,
            entity: Some(drawn),
            turn: paragon_core::frame::Turn {
                id,
                ..Default::default()
            },
        });
        app.world_mut().run_schedule(CreatureStep);
        assert_eq!(
            app.world().resource::<Began>().0,
            Some(PUT),
            "begun from the script's place"
        );
    }

    /// A model's crust node is placed where its world matrix's translation column puts it (`GetWorldTranslation`
    /// 0x0055DDF0 reads +0x6C, +0x7C, +0x8C), not at its local offset from its parent.
    #[test]
    fn a_crust_node_is_placed_at_its_world_translation() {
        let mut app = App::new();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.add_message::<crate::render::vfx::PlaceTeleport>()
            .add_systems(Update, places_to_world);
        let id = {
            let w = rules::rules_mut(app.world_mut());
            let area = w.add(
                ObjectType::Area,
                "area",
                "area",
                w.module(),
                paragon_core::math::Vec3::ZERO,
            );
            w.add(ObjectType::Creature, "c", "c", area, paragon_core::math::Vec3::ZERO)
        };
        let creature = crate::scripting::objects::spawn_drawing(
            app.world_mut(),
            id,
            (
                Transform::from_xyz(1.0, 2.0, 3.0),
                GlobalTransform::from_xyz(1.0, 2.0, 3.0),
            ),
        );
        app.world_mut().spawn((
            ChildOf(creature),
            crate::creature::model_parts::CrustHook(3),
            Transform::from_xyz(4.0, 5.0, 6.0),
            GlobalTransform::from_xyz(5.0, 7.0, 9.0),
        ));
        app.update();
        let w = rules::rules(app.world());
        assert_eq!(
            w.model_state(id).unwrap().posed.crust_nodes,
            vec![(3, Vec3::new(5.0, 7.0, 9.0).core())]
        );
    }

    /// `CCCreature::GetHeight` (0x006A1A30) brings the head node up to date before it reads it
    /// (`EnsureTransformsUpdated`, then `GetWorldTranslation`), so a creature whose model is drawn this frame, its
    /// nodes not yet propagated, gives the script world its head's height over its model, not the height of the origin
    /// under it.
    #[test]
    fn the_head_of_a_model_drawn_this_frame_gives_its_height() {
        // Fixture: the head node's height over the model's place, metres.
        const HEIGHT: f32 = 1.7;
        let mut app = App::new();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.add_message::<crate::render::vfx::PlaceTeleport>()
            .add_systems(Update, places_to_world);
        let id = {
            let w = rules::rules_mut(app.world_mut());
            let area = w.add(
                ObjectType::Area,
                "area",
                "area",
                w.module(),
                paragon_core::math::Vec3::ZERO,
            );
            w.add(ObjectType::Creature, "c", "c", area, paragon_core::math::Vec3::ZERO)
        };
        let creature =
            crate::scripting::objects::spawn_drawing(app.world_mut(), id, Transform::from_xyz(1.0, 2.0, 3.0));
        let head = app
            .world_mut()
            .spawn((
                ChildOf(creature),
                Name::new("head"),
                NamedNode::Head,
                Transform::from_xyz(0.0, 0.0, HEIGHT),
            ))
            .id();
        // Nothing has propagated: the head's GlobalTransform is still at the origin.
        assert_eq!(
            app.world().get::<GlobalTransform>(head).unwrap().translation(),
            Vec3::ZERO
        );
        app.update();
        let height = rules::rules(app.world()).model_state(id).unwrap().posed.head;
        assert!(height.is_some_and(|h| (h - HEIGHT).abs() < 1e-5), "{height:?}");
    }
}
