//! The models' places: core's places put into the world, the named nodes marked.

use crate::scripting::{Draws, rules};
use crate::vector::ToCore;
use crate::vector::ToGlam;
use bevy::ecs::system::{SystemParam, SystemState};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::world::state::movement_controller::Placed;

/// Each creature's place and facing into the script world, as it moves (GetPosition, GetLocation,
/// the nearest objects); first, a creature a script placed or turned (SetPosition, SetFacing, ...:
/// marked [`Placed`] on its object) is moved there, so the script's place is not lost to the drawn one (#22:
/// Mouse's human form set where the mouse is, bhm600cr_mouse's EVENT_TYPE_DIALOGUE). A creature a cut is playing
/// keeps its own place: the cut drives its model's place, not the object's (0x007CF450 sets the model's, not the
/// object's +0x120; DAOLib dev/CUTSCENES.md, "The actors"), so a script asks it where it was bound or where a script
/// put it, and the cut's release (0x007E10A0) can tell a creature a script moved from one it did not.
///
/// Exclusive: the places are written into core's world (the app writing rules data, plan-b2c's class b'). The bodies and
/// their models' nodes are read first, the world written, then a placed creature's drawing moved where the script put it.
///
/// The crust nodes, Prop01 and the root node are read as the graphics last updated them (`GetWorldTranslation` 0x0055DDF0,
/// last frame's propagation); the head as `CCCreature::GetHeight` (0x006A1A30) reads it, brought up to date first
/// (`heads`, [`crate::transforms::world_transform`]): this runs in `Update`, before the frame's propagation.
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
        // The nodes read below, each given to the object whose model holds it: from the nodes up, not down every node of
        // every model each frame (#333).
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
        // Each body as it stands: its drawing's place, its movement controller's state and orientation vector, whether a
        // cut plays it.
        let bodies: Vec<_> = creatures
            .iter()
            .filter_map(|(entity, draws, at, walker, acting)| {
                Some((
                    entity,
                    ids.get(draws.0).ok()?.0,
                    *at,
                    walker.map(|w| (w.sound_state(), w.orientation)),
                    acting,
                ))
            })
            .collect();
        (bodies, nodes, to_level)
    };
    // Each head's place in the level, its transforms brought up to date (`GetHeight` 0x006A1A30 calls
    // `EnsureTransformsUpdated` before `GetWorldTranslation`): a model drawn or a creature moved this frame gives its head
    // where it stands, not at the origin or a frame behind its body.
    if let Ok(transforms) = heads.get(world) {
        for places in nodes.values_mut() {
            places.head = places
                .head_node
                .and_then(|node| crate::transforms::world_transform(&transforms, node))
                .map(|global| to_level.transform_point3(global.translation()));
        }
    }
    // The creatures a script placed, each moved where the script put it: its drawing's place and turn, and its walker's
    // orientation vector.
    let mut moves = Vec::new();
    let w = rules::rules_mut(world);
    let placed = w.take_placed();
    for (entity, id, at, walker, acting) in bodies {
        let Some(_) = w.get(id) else { continue };
        // Its movement controller's state (+0xB20), which the enter and the leave of combat read inside a script's call.
        if let Some(c) = w.creature_mut(id) {
            c.movement_state = walker.map_or(0, |(state, _)| state);
        }
        let Some(place) = w.place_mut(id) else { continue };
        if placed.contains(&id) {
            moves.push((
                entity,
                place.position.glam(),
                Quat::from_rotation_z(place.facing().to_radians()),
                place.orientation,
            ));
            continue;
        }
        if !acting {
            place.position = at.translation.core();
            // The creature's orientation vector (+0x130) is what its movement controller's update leaves in the frame
            // (`MovementController::Update` 0x00A644E0 turns the frame's copy, `CCObject::SetOrientation` 0x00694CE0 writes it
            // back): the walker's vector as it is, not the bearing of the drawn turn made a vector again.
            match walker {
                Some((_, orientation)) => place.orientation = orientation,
                None => place.set_facing(at.rotation.to_euler(EulerRot::ZYX).0.to_degrees()),
            }
        }
        let ModelPlaces {
            mut crust,
            head,
            prop01,
            root,
            ..
        } = nodes.remove(&entity).unwrap_or_default();
        // What the model's pose hands the rules, for every object it poses (a placeable's crust hooks too: a projectile aims
        // at them, `GetTargetHookNode` 0x007E6F00, and a strike lands on hook 1, `CCPlaceable::GetStrikePoint` 0x0074D580).
        let Some(m) = w.model_state_mut(id) else { continue };
        let c = &mut m.posed;
        c.root_node = root.map(|(at, turn)| (at.core(), turn.core()));
        // Its model's crust nodes, where the animation has them (the melee rings 1 to 9 are centred on them,
        // melee_ring.rs: the node's world place as the graphics last updated it, 0x0055DDF0), by id (each reader finds
        // a hook by its id).
        crust.sort_by_key(|(id, ..)| *id);
        c.crust_nodes = crust.iter().map(|(id, at, _)| (*id, at.core())).collect();
        // Their world rotations and the model's own, which the look-at's eye placement reads (`GetModelEyePlacement` 0x006CA450).
        c.crust_turns = crust.iter().map(|(_, _, turn)| turn.core()).collect();
        c.model_turn = Some(at.rotation.core());
        // Its node `head`'s height above the model's own z (the attack's sight ends, 0x0067C750 via slot 0x1B0).
        c.head = head.map(|h| h.z - at.translation.z);
        // Its node Prop01, where a plain ranged attack's arrow is held (as `crate::render::vfx::hold_point` finds it, crust 0).
        c.prop01 = prop01.map(|(at, turn)| (at.core(), turn.core()));
    }
    let Ok(mut p) = places.get_mut(world) else {
        return;
    };
    for (entity, translation, rotation, orientation) in moves {
        // Its effects' emitters leave no streak along the move (SetPlaceTeleport 0x00547940).
        p.teleports.write(crate::render::vfx::PlaceTeleport(entity));
        if let Ok((_, _, mut at, walker, _)) = p.creatures.get_mut(entity) {
            at.translation = translation;
            at.rotation = rotation;
            if let Some(mut walker) = walker {
                walker.orientation = orientation;
            }
        }
    }
}

/// What [`places_to_world`] reads of the app and moves: the bodies, their models' nodes and the level's root, and the
/// teleports of the placed.
#[derive(SystemParam)]
pub(in crate::scripting) struct Places<'w, 's> {
    teleports: MessageWriter<'w, crate::render::vfx::PlaceTeleport>,
    creatures: Query<
        'w,
        's,
        (
            Entity,
            &'static Draws,
            &'static mut Transform,
            Option<&'static mut crate::world::level::Walker>,
            Has<crate::conversation::cutscene::Acting>,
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

/// A creature a script has just placed (`SetPosition`, a pooled creature taken by `CreateObject`: marked [`Placed`] on its
/// object) is moved where the script put it before any command of this frame begins. The exe's `SetPosition` writes the
/// object's place at once (0x006B5EF0), and the commands that follow read it; `places_to_world`, later in the frame, would
/// leave a command beginning in the frame of the placement to search from the creature's drawn place (a pooled creature
/// taken from its parking at (65505, 65505) found no path, #417). `places_to_world` still takes the markers and does the
/// same.
pub(in crate::scripting) fn place_early(
    rules: rules::Rules,
    placed: Query<(), With<Placed>>,
    mut teleports: MessageWriter<crate::render::vfx::PlaceTeleport>,
    mut creatures: Query<(Entity, &Draws, &mut Transform, Option<&mut crate::world::level::Walker>)>,
    pass: Res<crate::scripting::world_pass::PassCreature>,
) {
    let mut turn = creatures.iter_many_mut(&pass.entity);
    while let Some(item) = turn.fetch_next() {
        // The creature's entity where it is not of this query (no performer) is passed by.
        let Ok((entity, draws, mut at, walker)) = item else {
            continue;
        };
        // Its object placed by a script since the host last moved its drawing.
        if !placed.contains(draws.0) {
            continue;
        }
        let Some(place) = rules.drawn_place(draws) else {
            continue;
        };
        teleports.write(crate::render::vfx::PlaceTeleport(entity));
        at.translation = place.position.glam();
        at.rotation = Quat::from_rotation_z(place.facing().to_radians());
        if let Some(mut walker) = walker {
            walker.orientation = place.orientation;
        }
    }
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
    /// The node `SyncAlign::UpdateRecord` (0x007C17C0) finds by the name "root" (`Object::FindRootNodeByName`, string 0x00B21F50).
    /// The lookup is case-insensitive and goes down the children: `ObjectNode::FindNodeByName` (0x0055E280) compares with
    /// `EqualsNoCase`, from `FindRootNodeByName` (0x005426E0).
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
    use paragon_core::world::state::object::ObjectType;

    /// A creature a cut plays keeps its own place in the script world while its drawing moves (0x007CF450: the
    /// cut sets the model's place, not the object's +0x120); one a script places is moved there all the same, and
    /// one no cut plays follows its drawing (#218).
    #[test]
    fn an_acting_creature_keeps_its_own_place() {
        let mut app = App::new();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.add_message::<crate::render::vfx::PlaceTeleport>()
            .add_systems(Update, places_to_world);
        let (acting, walking) = {
            let w = rules::rules_mut(app.world_mut());
            let area = w.add(
                ObjectType::Area,
                "area",
                "area",
                w.module(),
                paragon_core::math::Vec3::ZERO,
            );
            let a = w.add(
                ObjectType::Creature,
                "teagan",
                "teagan",
                area,
                Vec3::new(1.0, 2.0, 3.0).core(),
            );
            let b = w.add(
                ObjectType::Creature,
                "perth",
                "perth",
                area,
                Vec3::new(1.0, 2.0, 3.0).core(),
            );
            (a, b)
        };
        let moved = Transform::from_xyz(9.0, 9.0, 0.0);
        let drawn = crate::scripting::objects::spawn_drawing(
            app.world_mut(),
            acting,
            (moved, crate::conversation::cutscene::Acting),
        );
        crate::scripting::objects::spawn_drawing(app.world_mut(), walking, moved);
        app.update();
        let place = |app: &App, o: u32| rules::rules(app.world()).place(o).unwrap().position;
        assert_eq!(place(&app, acting), Vec3::new(1.0, 2.0, 3.0).core());
        assert_eq!(place(&app, walking), Vec3::new(9.0, 9.0, 0.0).core());
        // A script's SetPosition on the acting creature: its place is the script's, and its drawing goes there.
        {
            let w = rules::rules_mut(app.world_mut());
            w.place_mut(acting).unwrap().position = Vec3::new(5.0, 6.0, 7.0).core();
            w.mark_placed(acting);
        }
        app.update();
        assert_eq!(place(&app, acting), Vec3::new(5.0, 6.0, 7.0).core());
        assert_eq!(
            app.world().get::<Transform>(drawn).unwrap().translation,
            Vec3::new(5.0, 6.0, 7.0)
        );
    }

    /// When a script places a creature in a frame (`SetPosition` writes the object's place at once, 0x006B5EF0) before
    /// the creature's turn, the creature's command step of that frame shall begin from the script's place: the step reads
    /// the creature's place off its drawing (`CommandHost::here`), which is moved there before the step (#417: a pooled
    /// creature taken from its parking found no path from it).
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
                    place_early,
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

    /// `CCCreature::GetHeight` (0x006A1A30) brings the head node up to date before it reads it (`EnsureTransformsUpdated`,
    /// then `GetWorldTranslation`), so a creature whose model is drawn this frame, its nodes not yet propagated, gives the
    /// script world its head's height over its model, not the height of the origin under it.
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
