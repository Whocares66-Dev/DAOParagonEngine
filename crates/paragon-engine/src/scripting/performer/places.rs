//! The models' places: each drawing made from its object's place (the rules' position, one way), and what the models'
//! poses hand the rules (their named nodes, marked as they are named).

use crate::scripting::Draws;
use crate::scripting::objects::Drawings;
use crate::vector::ToCore;
use crate::vector::ToGlam;
use bevy::ecs::entity::EntityHashMap;
use bevy::ecs::system::SystemParam;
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
/// ([`placed_drawings`]).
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

/// The drawing of the creature whose turn it is ([`crate::scripting::world_pass::PassCreature`]) put where its
/// rules' place stands before its command step (a place a script set before its turn, #417), in O(1) without scanning
/// every `Place` in the world.
pub(in crate::scripting) fn draw_pass_creature_place(
    pass: Res<crate::scripting::world_pass::PassCreature>,
    table: Res<paragon_core::world::state::object_table::Objects>,
    objects: Query<(&Place, &Object, &Drawings)>,
    mut drawings: Query<&mut Transform, (With<Draws>, Without<crate::conversation::cutscene::Acting>)>,
) {
    if pass.entity.is_none() {
        return;
    }
    let Some((place, object, drawn)) = table.entity(pass.id).and_then(|e| objects.get(e).ok()) else {
        return;
    };
    for &drawing in drawn.collection() {
        if let Ok(at) = drawings.get_mut(drawing) {
            draw_at(at, place, object.kind);
        }
    }
}

/// The drawings of each object a script placed, as the rules told it ([`Placed`]), put at its place at once, a cut's
/// actor's too. The model is placed as any move places it: `CCObject::SetPosition` (0x00695540, a script's SetPosition
/// and `SetLocation` 0x00696F90 alike) reaches the model through `CCObject::OnPositionChanged` (0x00697AE0) and
/// `AnimBase::SetPosition(Vector4f*)` (0x00A5CD50), which calls the model's `SetPlaceXYZ` (0x00543590), a plain
/// `SetPlace`. Its emitters' motion frames are therefore left as they are, and the particles born in the frame are
/// spread along the move and take its velocity; no [`crate::render::vfx::PlaceTeleport`] is written. The teleporting
/// placement (`SetPlaceTeleport` 0x00547940) is `AnimBase::SetPosition(const Vector4f&)`'s (0x00A5CDF0), called by
/// `CProjectile::Launch` (0x007E80E0) and `CCVisualEffect::SetPosition` (0x007E9A10) alone. Run once a frame, after
/// the world's frame, as the telling was taken there.
pub(in crate::scripting) fn placed_drawings(
    mut told: MessageReader<Placed>,
    table: Res<paragon_core::world::state::object_table::Objects>,
    objects: Query<(&Place, &Object, &Drawings)>,
    mut drawings: Query<&mut Transform, With<Draws>>,
) {
    for placed in told.read() {
        let Some((place, object, drawn)) = table.entity(placed.object).and_then(|e| objects.get(e).ok()) else {
            continue;
        };
        for &drawing in drawn.collection() {
            if let Ok(at) = drawings.get_mut(drawing) {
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
    let rotation = if kind == ObjectType::Creature {
        crate::vector::yaw_rotation(place.orientation)
    } else if place.rotation.y_axis() == place.orientation {
        // Unrotated since its placement quaternion was loaded: keep the drawing's full 3-D turn
        // untouched so props pitched near ±90° (where +Y is nearly vertical) cannot suffer a
        // degenerate `atan2(0, 0)` 180° flip.
        at.rotation
    } else {
        // The bearing of the drawing's +y now and the one its place asks.
        let ahead = at.rotation * Vec3::Y;
        if ahead.x * ahead.x + ahead.y * ahead.y < 1e-8 {
            at.rotation
        } else {
            let bearing = (-ahead.x).atan2(ahead.y);
            Quat::from_rotation_z(place.facing().to_radians() - bearing) * at.rotation
        }
    };
    if at.rotation != rotation {
        at.rotation = rotation;
    }
}

#[derive(Default)]
pub(in crate::scripting) struct PlacesScratch {
    nodes: EntityHashMap<ModelPlaces>,
    owners: EntityHashMap<Option<Entity>>,
    cached_heads: EntityHashMap<Vec3>,
    dirty_owners: bevy::ecs::entity::EntityHashSet,
    last_to_level: Option<bevy::math::Affine3A>,
    initialized: bool,
}

/// What the models' poses hand the rules each frame: each creature's movement controller's state, and the nodes the
/// rules read of a model (the crust nodes, the head, Prop01, the root node) with its turn. The places are not among
/// them: the rules' own, each drawing made from its object's ([`draw_places`]).
///
/// The models and movement state are written directly on the objects their drawings name.
///
/// The crust nodes, Prop01 and the root node are read as the graphics last updated them (`GetWorldTranslation`
/// 0x0055DDF0, last frame's propagation); the head as `CCCreature::GetHeight` (0x006A1A30) reads it, brought up to date
/// first (`heads`, [`crate::transforms::world_transform`]): this runs in `Update`, before the frame's propagation.
///
/// It runs before the world's frame, whose look-at takes its own head's turn off the posed eye node
/// (`GetModelEyePlacement` 0x006CA450): the turn it holds then is the one last drawn, so the pose must be too (#642).
pub(in crate::scripting) fn places_to_world(
    places: Places,
    heads: bevy::transform::helper::TransformHelper,
    mut objects: Query<(
        &Object,
        Option<&mut paragon_core::game::combat::CreatureData>,
        Option<&mut paragon_core::world::state::object::model_state::ModelState>,
    )>,
    mut scratch: Local<PlacesScratch>,
) {
    let Places {
        creatures,
        added_creatures,
        mut removed_creatures,
        pose_gates,
        parents,
        changed_parents,
        hooks,
        changed_hooks,
        mut removed_hooks,
        weapon_holders,
        named,
        changed_named,
        mut removed_named,
        roots,
    } = places;
    let PlacesScratch {
        nodes,
        owners,
        cached_heads,
        dirty_owners,
        last_to_level,
        initialized,
    } = &mut *scratch;

    let topology_changed = !changed_parents.is_empty()
        || !added_creatures.is_empty()
        || !removed_hooks.is_empty()
        || !removed_named.is_empty()
        || !removed_creatures.is_empty();
    if topology_changed {
        // A single rebuild covers every node removed this frame.
        removed_hooks.clear();
        removed_named.clear();
        removed_creatures.clear();
        owners.clear();
    }
    let to_level = roots
        .single()
        .map_or(bevy::math::Affine3A::IDENTITY, |r| r.affine().inverse());
    let to_level_changed = *last_to_level != Some(to_level);
    if to_level_changed {
        *last_to_level = Some(to_level);
    }
    let full_rebuild = !*initialized || to_level_changed || topology_changed;
    *initialized = true;
    dirty_owners.clear();

    let mut owner_of = |node: Entity| -> Option<Entity> {
        if let Some(&cached) = owners.get(&node)
            && cached.is_none_or(|e| creatures.contains(e))
        {
            return cached;
        }
        let mut cur = Some(node);
        let mut found = None;
        while let Some(e) = cur {
            if weapon_holders.contains(e) {
                break;
            }
            if creatures.contains(e) {
                found = Some(e);
                break;
            }
            cur = parents.get(e).ok().map(ChildOf::parent);
        }
        owners.insert(node, found);
        found
    };
    let compute_pose = |global: &GlobalTransform| -> (Vec3, Quat) {
        let at = to_level.transform_point3(global.translation());
        let (_, turn, _) = (to_level * global.affine()).to_scale_rotation_translation();
        (at, turn)
    };

    if full_rebuild {
        for entry in nodes.values_mut() {
            entry.clear();
        }
        for (node, hook, global) in &hooks {
            if let Some(object) = owner_of(node) {
                let (at, turn) = compute_pose(&global);
                let entry = nodes.entry(object).or_default();
                entry.crust.push((node, i32::from(hook.0), at, turn));
                entry.crust_dirty = true;
            }
        }
        for (node, name, global) in &named {
            if let Some(object) = owner_of(node) {
                let entry = nodes.entry(object).or_default();
                match name {
                    NamedNode::Root => {
                        if entry.root_node.is_none() {
                            entry.root_node = Some(node);
                            entry.root = Some(compute_pose(&global));
                        }
                    }
                    NamedNode::Head => {
                        entry.head_node.get_or_insert(node);
                    }
                    NamedNode::Prop01 => {
                        if entry.prop01_node.is_none() {
                            entry.prop01_node = Some(node);
                            entry.prop01 = Some(compute_pose(&global));
                        }
                    }
                }
            }
        }
    } else {
        for (node, hook, global) in &changed_hooks {
            let Some(object) = owner_of(node) else {
                continue;
            };
            let (at, turn) = compute_pose(&global);
            let id = i32::from(hook.0);
            let entry = nodes.entry(object).or_default();
            if let Some(existing) = entry.crust.iter_mut().find(|(e, ..)| *e == node) {
                if existing.1 != id {
                    existing.1 = id;
                    entry.crust_dirty = true;
                }
                existing.2 = at;
                existing.3 = turn;
            } else {
                entry.crust.push((node, id, at, turn));
                entry.crust_dirty = true;
            }
            dirty_owners.insert(object);
        }
        for (node, name, global) in &changed_named {
            let Some(object) = owner_of(node) else {
                continue;
            };
            let entry = nodes.entry(object).or_default();
            match name {
                NamedNode::Root => {
                    if entry.root_node.is_none() || entry.root_node == Some(node) {
                        entry.root_node = Some(node);
                        entry.root = Some(compute_pose(&global));
                        dirty_owners.insert(object);
                    }
                }
                NamedNode::Head => {
                    if entry.head_node.is_none() {
                        entry.head_node = Some(node);
                        dirty_owners.insert(object);
                    }
                }
                NamedNode::Prop01 => {
                    if entry.prop01_node.is_none() || entry.prop01_node == Some(node) {
                        entry.prop01_node = Some(node);
                        entry.prop01 = Some(compute_pose(&global));
                        dirty_owners.insert(object);
                    }
                }
            }
        }
    }

    // Each head's place in the level, its transforms brought up to date (`GetHeight` 0x006A1A30 calls
    // `EnsureTransformsUpdated` before `GetWorldTranslation`): a model drawn or a creature moved this frame gives its
    // head where it stands, not at the origin or a frame behind its body. Stationary pose-gated creatures reuse their
    // cached head position to avoid redundant bone-chain traversals.
    for (&owner, entry) in nodes.iter_mut() {
        let Some(node) = entry.head_node else {
            continue;
        };
        let can_reuse = !to_level_changed
            && pose_gates
                .of(owner)
                .is_some_and(crate::creature::pose_gate::PoseGate::is_held)
            && creatures.get(owner).is_ok_and(|(_, _, at, _)| !at.is_changed());
        if can_reuse && let Some(&cached) = cached_heads.get(&owner) {
            if entry.head != Some(cached) {
                entry.head = Some(cached);
                dirty_owners.insert(owner);
            }
        } else if let Some(global) = crate::transforms::world_transform(&heads, node) {
            let at = to_level.transform_point3(global.translation());
            cached_heads.insert(owner, at);
            if entry.head != Some(at) {
                entry.head = Some(at);
                dirty_owners.insert(owner);
            }
        } else {
            cached_heads.remove(&owner);
            if entry.head.take().is_some() {
                dirty_owners.insert(owner);
            }
        }
    }

    for (entity, draws, at, walker) in &creatures {
        let Ok((_, creature, model)) = objects.get_mut(draws.0) else {
            continue;
        };
        // Its movement controller's state (+0xB20), which the enter and the leave of combat read inside a script's
        // call.
        if let Some(mut c) = creature {
            let next = walker.map_or(0, |w| w.sound_state());
            if c.movement_state != next {
                c.movement_state = next;
            }
        }
        // What the model's pose hands the rules, for every object it poses (a placeable's crust hooks too: a projectile
        // aims at them, `GetTargetHookNode` 0x007E6F00, and a strike lands on hook 1, `CCPlaceable::GetStrikePoint`
        // 0x0074D580).
        let Some(mut m) = model else { continue };
        if !full_rebuild && !dirty_owners.contains(&entity) && !at.is_changed() && !m.is_added() {
            continue;
        }
        let c = &mut m.bypass_change_detection().posed;
        if let Some(entry) = nodes.get_mut(&entity) {
            c.root_node = entry.root.map(|(at, turn)| (at.core(), turn.core()));
            // Its model's crust nodes, where the animation has them (the melee rings 1 to 9 are centred on them,
            // melee_ring.rs: the node's world place as the graphics last updated it, 0x0055DDF0), by id (each reader
            // finds a hook by its id).
            if entry.crust_dirty {
                entry.crust.sort_unstable_by_key(|&(_, id, ..)| id);
                entry.crust_dirty = false;
            }
            c.crust_nodes.clear();
            c.crust_nodes
                .extend(entry.crust.iter().map(|&(_, id, at, _)| (id, at.core())));
            // Their world rotations and the model's own, which the look-at's eye placement reads
            // (`GetModelEyePlacement` 0x006CA450).
            c.crust_turns.clear();
            c.crust_turns
                .extend(entry.crust.iter().map(|&(_, _, _, turn)| turn.core()));
            c.model_turn = Some(at.rotation.core());
            // Its node `head`'s height above the model's own z (the attack's sight ends, 0x0067C750 via slot 0x1B0).
            c.head = entry.head.map(|h| h.z - at.translation.z);
            // Its node Prop01, where an attack's arrow is held (core's `caster_hold_node`, caster hook 0).
            c.prop01 = entry.prop01.map(|(at, turn)| (at.core(), turn.core()));
        } else {
            c.root_node = None;
            c.crust_nodes.clear();
            c.crust_turns.clear();
            c.model_turn = Some(at.rotation.core());
            c.head = None;
            c.prop01 = None;
        }
    }
    if full_rebuild {
        nodes.retain(|entity, _| creatures.contains(*entity));
        cached_heads.retain(|entity, _| creatures.contains(*entity));
        let expected_nodes = hooks.iter().len() + named.iter().len();
        if owners.len() > expected_nodes.saturating_mul(2).max(256) {
            owners.retain(|node, _| hooks.contains(*node) || named.contains(*node));
        }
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
            Ref<'static, Transform>,
            Option<&'static crate::world::level::Walker>,
        ),
    >,
    added_creatures: Query<'w, 's, (), Added<Draws>>,
    removed_creatures: RemovedComponents<'w, 's, Draws>,
    pose_gates: crate::creature::figure::Figured<'w, 's, &'static crate::creature::pose_gate::PoseGate>,
    parents: Query<'w, 's, &'static ChildOf>,
    changed_parents: Query<
        'w,
        's,
        (),
        (
            Changed<ChildOf>,
            Or<(
                With<crate::creature::model_parts::CrustHook>,
                With<NamedNode>,
                With<Draws>,
            )>,
        ),
    >,
    hooks: Query<
        'w,
        's,
        (
            Entity,
            &'static crate::creature::model_parts::CrustHook,
            Ref<'static, GlobalTransform>,
        ),
    >,
    changed_hooks: Query<
        'w,
        's,
        (
            Entity,
            &'static crate::creature::model_parts::CrustHook,
            Ref<'static, GlobalTransform>,
        ),
        Or<(
            Added<crate::creature::model_parts::CrustHook>,
            Changed<crate::creature::model_parts::CrustHook>,
            Changed<GlobalTransform>,
        )>,
    >,
    removed_hooks: RemovedComponents<'w, 's, crate::creature::model_parts::CrustHook>,
    weapon_holders: Query<'w, 's, (), With<crate::creature::model_parts::WeaponHolder>>,
    named: Query<'w, 's, (Entity, &'static NamedNode, Ref<'static, GlobalTransform>)>,
    changed_named: Query<
        'w,
        's,
        (Entity, &'static NamedNode, Ref<'static, GlobalTransform>),
        Or<(Added<NamedNode>, Changed<NamedNode>, Changed<GlobalTransform>)>,
    >,
    removed_named: RemovedComponents<'w, 's, NamedNode>,
    roots: Query<'w, 's, &'static GlobalTransform, With<crate::world::level::LevelRoot>>,
}

/// The places of an object's model's nodes that `places_to_world` gives the script world, in the level's space.
#[derive(Default)]
struct ModelPlaces {
    /// Each crust node: its entity, its id, its world place and its world rotation.
    crust: Vec<(Entity, i32, Vec3, Quat)>,
    /// True when `crust` needs re-sorting by hook id before writing to `ModelState`.
    crust_dirty: bool,
    /// The node `head`, and its place, brought up to date once the nodes are read.
    head_node: Option<Entity>,
    head: Option<Vec3>,
    /// The node Prop01: its entity, world place and rotation, where a plain ranged attack's arrow is held and leaves from.
    prop01_node: Option<Entity>,
    prop01: Option<(Vec3, Quat)>,
    /// The node named "root": its entity, world place and rotation, for the sync-align (`UpdateRecord` 0x007C17C0).
    root_node: Option<Entity>,
    root: Option<(Vec3, Quat)>,
}

impl ModelPlaces {
    fn clear(&mut self) {
        self.crust.clear();
        self.crust_dirty = false;
        self.head_node = None;
        self.head = None;
        self.prop01_node = None;
        self.prop01 = None;
        self.root_node = None;
        self.root = None;
    }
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
    use paragon_core::world::World as RulesWorld;
    use paragon_core::world::state::object_table::Objects;

    fn object_entity(app: &App, id: u32) -> Entity {
        app.world().resource::<Objects>().entity(id).unwrap()
    }

    fn place(app: &App, id: u32) -> &Place {
        app.world().get::<Place>(object_entity(app, id)).unwrap()
    }

    fn model_state(app: &App, id: u32) -> &paragon_core::world::state::object::model_state::ModelState {
        app.world()
            .get::<paragon_core::world::state::object::model_state::ModelState>(object_entity(app, id))
            .unwrap()
    }

    fn script_place(app: &mut App, id: u32, at: Vec3) {
        let object = object_entity(app, id);
        app.world_mut().get_mut::<Place>(object).unwrap().position = at.core();
        app.world_mut()
            .resource_mut::<Messages<Placed>>()
            .write(Placed { object: id });
    }

    /// An app with the rules' world and the frame's drawing of the places after the world's frame, as the script plugin
    /// has them: the scripts' places, the places drawn, the poses read.
    fn drawn_places(world: RulesWorld) -> App {
        let mut app = App::new();
        world.move_into(app.world_mut());
        app.add_message::<crate::render::vfx::PlaceTeleport>()
            .add_message::<Placed>()
            .add_systems(Update, (placed_drawings, draw_places, places_to_world).chain());
        app
    }

    /// When a script places an object, its drawing shall be put at the place as a move puts it, and no emitter of its
    /// effects shall be told of a teleport. [CCObject::SetPosition 0x00695540 -> OnPositionChanged 0x00697AE0 ->
    /// AnimBase::SetPosition(Vector4f*) 0x00A5CD50 -> SetPlaceXYZ 0x00543590, a plain SetPlace; SetPlaceTeleport
    /// 0x00547940 is reached from 0x00A5CDF0 alone]
    #[test]
    fn a_script_placing_an_object_moves_its_drawing_and_tells_no_teleport() {
        /// Fixture: where the object stood and where the script puts it.
        const STOOD: Vec3 = Vec3::new(1.0, 2.0, 3.0);
        const PUT: Vec3 = Vec3::new(5.0, 6.0, 7.0);
        let mut world = RulesWorld::default();
        let id = creature(&mut world, "carrier", STOOD);
        let mut app = drawn_places(world);
        let drawn = crate::scripting::objects::spawn_drawing(app.world_mut(), id, Transform::from_translation(STOOD));
        app.update();
        script_place(&mut app, id, PUT);
        app.update();
        assert_eq!(app.world().get::<Transform>(drawn).unwrap().translation, PUT);
        let teleports = app
            .world_mut()
            .resource_mut::<Messages<crate::render::vfx::PlaceTeleport>>()
            .drain()
            .count();
        assert_eq!(teleports, 0, "the emitters keep their motion frames across the move");
    }

    /// A creature made in an area of the rules' world at `at`, by its tag.
    fn creature(w: &mut RulesWorld, tag: &str, at: Vec3) -> u32 {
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
        let mut world = RulesWorld::default();
        let acting = creature(&mut world, "teagan", Vec3::new(1.0, 2.0, 3.0));
        let walking = creature(&mut world, "perth", Vec3::new(1.0, 2.0, 3.0));
        let mut app = drawn_places(world);
        let moved = Transform::from_xyz(9.0, 9.0, 0.0);
        let drawn = crate::scripting::objects::spawn_drawing(
            app.world_mut(),
            acting,
            (moved, crate::conversation::cutscene::Acting),
        );
        let walked = crate::scripting::objects::spawn_drawing(app.world_mut(), walking, moved);
        app.update();
        let drawing = |app: &App, e: Entity| app.world().get::<Transform>(e).unwrap().translation;
        assert_eq!(place(&app, acting).position, Vec3::new(1.0, 2.0, 3.0).core());
        assert_eq!(drawing(&app, drawn), Vec3::new(9.0, 9.0, 0.0), "the cut's place");
        assert_eq!(place(&app, walking).position, Vec3::new(1.0, 2.0, 3.0).core());
        assert_eq!(drawing(&app, walked), Vec3::new(1.0, 2.0, 3.0), "its place's");
        // A script's SetPosition on the acting creature: its place is the script's, and its drawing goes there.
        script_place(&mut app, acting, Vec3::new(5.0, 6.0, 7.0));
        app.update();
        assert_eq!(place(&app, acting).position, Vec3::new(5.0, 6.0, 7.0).core());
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
        let mut world = RulesWorld::default();
        let id = creature(&mut world, "c", STOOD);
        let mut app = App::new();
        world.move_into(app.world_mut());
        app.init_resource::<Seen>()
            .add_schedule(schedule(ClientPass))
            .add_plugins(RootMotionPlugin);
        let drawn = crate::scripting::objects::spawn_drawing(app.world_mut(), id, Transform::from_translation(STOOD));
        let facing = paragon_core::math::Vec3::from_angle(FACING);
        let object = object_entity(&app, id);
        app.add_systems(
            ClientPass,
            (
                // The walk's step, as it leaves the creature (`leave`).
                (move |mut places: Query<&mut Place>| {
                    crate::movement::walk::walk_system::write_place(
                        places.get_mut(object).unwrap(),
                        Some(STEPPED),
                        Some(facing),
                    );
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
        assert_eq!(place(&app, id).position, STEPPED.core(), "the rules' place");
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
        let mut world = RulesWorld::default();
        let still = creature(&mut world, "still", AT);
        let area = world.place(still).unwrap().area;
        let chest = world.add(ObjectType::Placeable, "chest", "chest", area, AT.core());
        let mut app = drawn_places(world);
        app.init_resource::<ChangedSeen>().add_systems(
            Update,
            (|changed: Query<(), Changed<Place>>, mut seen: ResMut<ChangedSeen>| seen.0.push(changed.iter().count()))
                .after(places_to_world),
        );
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
        /// Fixture: where the script puts the two creatures.
        const PUT: Vec3 = Vec3::new(4.0, 5.0, 6.0);
        const PUT_SECOND: Vec3 = Vec3::new(7.0, 8.0, 9.0);
        /// Where the creature's step found its drawing as it began.
        #[derive(Resource, Default)]
        struct Began(Option<Vec3>);
        let mut world = RulesWorld::default();
        let id = creature(&mut world, "c", PARKED);
        let area = world.place(id).unwrap().area;
        let second = world.add(ObjectType::Creature, "c2", "c2", area, PARKED.core());
        let mut app = App::new();
        world.move_into(app.world_mut());
        app.add_message::<crate::render::vfx::PlaceTeleport>()
            .add_message::<Placed>()
            .init_resource::<Began>()
            .add_schedule(schedule(CreatureStep))
            .add_systems(
                CreatureStep,
                (
                    draw_pass_creature_place,
                    |pass: Res<PassCreature>, at: Query<&Transform>, mut began: ResMut<Began>| {
                        began.0 = pass.entity.and_then(|e| at.get(e).ok()).map(|t| t.translation);
                    },
                )
                    .chain(),
            );
        let drawn = crate::scripting::objects::spawn_drawing(app.world_mut(), id, Transform::from_translation(PARKED));
        let drawn_second =
            crate::scripting::objects::spawn_drawing(app.world_mut(), second, Transform::from_translation(PARKED));
        // The script's SetPosition on both creatures before their turns in the same frame.
        script_place(&mut app, id, PUT);
        script_place(&mut app, second, PUT_SECOND);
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
            "first creature begun from the script's place"
        );
        app.world_mut().insert_resource(PassCreature {
            id: second,
            entity: Some(drawn_second),
            turn: paragon_core::frame::Turn {
                id: second,
                ..Default::default()
            },
        });
        app.world_mut().run_schedule(CreatureStep);
        assert_eq!(
            app.world().resource::<Began>().0,
            Some(PUT_SECOND),
            "second creature also synced on its consecutive turn"
        );
    }

    /// A model's crust node is placed where its world matrix's translation column puts it (`GetWorldTranslation`
    /// 0x0055DDF0 reads +0x6C, +0x7C, +0x8C), not at its local offset from its parent.
    #[test]
    fn a_crust_node_is_placed_at_its_world_translation() {
        let mut world = RulesWorld::default();
        let id = creature(&mut world, "c", Vec3::ZERO);
        let mut app = App::new();
        world.move_into(app.world_mut());
        app.add_message::<crate::render::vfx::PlaceTeleport>()
            .add_systems(Update, places_to_world);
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
        assert_eq!(
            model_state(&app, id).posed.crust_nodes,
            vec![(3, Vec3::new(5.0, 7.0, 9.0).core())]
        );
    }

    /// When a creature that stands still looks at a thing that stands still, its head shall turn to it and stay, not
    /// swing about it (#642): the eye node's pose, the head's turn in it, is read before the look-at takes that turn
    /// off (`GetModelEyePlacement` 0x006CA450).
    #[test]
    fn a_head_turned_to_a_still_target_comes_to_rest() {
        use crate::creature::lookat::{LookAt, look_at, update_look_at};
        use bevy::transform::TransformSystems;
        use paragon_core::animation::look_at::{FRAME_SECONDS, model_eye_rotation};
        use std::f32::consts::FRAC_PI_4;
        /// Fixture: the target's bearing in degrees, inside the head's 45.
        const BEARING: f32 = 25.0;
        let mut world = RulesWorld::default();
        let id = creature(&mut world, "c", Vec3::ZERO);
        let hero = world.hero();
        let area = world.place(id).unwrap().area;
        let place = world.place_mut(hero).unwrap();
        place.area = area;
        place.position = paragon_core::math::Vec3::from_angle(BEARING) * 3.0;
        world.look_at(id).unwrap().set_conversation_target(Some(hero));
        let mut app = App::new();
        world.move_into(app.world_mut());
        app.init_resource::<Time>()
            .add_plugins(bevy::transform::TransformPlugin)
            .add_systems(Update, (places_to_world, update_look_at).chain())
            .add_systems(PostUpdate, look_at.before(TransformSystems::Propagate));
        let drawn = crate::scripting::objects::spawn_drawing(app.world_mut(), id, Transform::IDENTITY);
        let head = app.world_mut().spawn((Transform::IDENTITY, ChildOf(drawn))).id();
        app.world_mut().spawn((
            crate::creature::model_parts::CrustHook(5),
            Transform::from_rotation(model_eye_rotation().conjugate().glam()),
            ChildOf(head),
        ));
        // A one second clip that turns the head as far as the controller asks: -45 to 45 degrees after its first frame.
        let turns: Box<[(f32, Quat)]> = Box::new([
            (FRAME_SECONDS, Quat::from_rotation_z(-FRAC_PI_4)),
            (1.0, Quat::from_rotation_z(FRAC_PI_4)),
        ]);
        let clips = [0; 3].map(|bone| vec![(bone, turns.clone())]);
        let look = LookAt::with_test_channels(
            vec![head],
            Default::default(),
            (clips, Default::default()),
            Default::default(),
        );
        app.world_mut()
            .spawn((crate::creature::figure::FigureOf(drawn), look, ChildOf(drawn)));
        let mut frame = || {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_millis(16));
            app.update();
            let turn = app.world().get::<Transform>(head).unwrap().rotation;
            turn.to_euler(EulerRot::ZXY).0.to_degrees()
        };
        for _ in 0..300 {
            frame();
        }
        let turned: Vec<f32> = (0..12).map(|_| frame()).collect();
        assert!(turned.iter().all(|yaw| (yaw - BEARING).abs() < 0.01), "{turned:?}");
    }

    /// `CCCreature::GetHeight` (0x006A1A30) brings the head node up to date before it reads it
    /// (`EnsureTransformsUpdated`, then `GetWorldTranslation`), so a creature whose model is drawn this frame, its
    /// nodes not yet propagated, gives the script world its head's height over its model, not the height of the origin
    /// under it.
    #[test]
    fn the_head_of_a_model_drawn_this_frame_gives_its_height() {
        // Fixture: the head node's height over the model's place, metres.
        const HEIGHT: f32 = 1.7;
        let mut world = RulesWorld::default();
        let id = creature(&mut world, "c", Vec3::ZERO);
        let mut app = App::new();
        world.move_into(app.world_mut());
        app.add_message::<crate::render::vfx::PlaceTeleport>()
            .add_systems(Update, places_to_world);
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
        let height = model_state(&app, id).posed.head;
        assert!(height.is_some_and(|h| (h - HEIGHT).abs() < 1e-5), "{height:?}");
    }

    /// Updating per-frame posed bone caches and unchanged movement states in `places_to_world` must not mark
    /// `CreatureData` or `ModelState` changed, so `Changed<ModelState>` watchers (`redraw_changed`, `redraw_worn`)
    /// stay on their fast path.
    #[test]
    fn places_to_world_does_not_poison_creature_or_model_state_change_detection() {
        #[derive(Resource, Default)]
        struct Counts(Vec<(usize, usize)>);
        let mut world = RulesWorld::default();
        let id = creature(&mut world, "c", Vec3::ZERO);
        let mut app = drawn_places(world);
        app.init_resource::<Counts>().add_systems(
            Update,
            (|creatures: Query<(), Changed<paragon_core::game::combat::CreatureData>>,
              models: Query<(), Changed<paragon_core::world::state::object::model_state::ModelState>>,
              mut counts: ResMut<Counts>| {
                counts.0.push((creatures.iter().count(), models.iter().count()));
            })
            .after(places_to_world),
        );
        crate::scripting::objects::spawn_drawing(app.world_mut(), id, Transform::IDENTITY);
        app.update();
        app.update();
        assert_eq!(
            app.world().resource::<Counts>().0.last(),
            Some(&(0, 0)),
            "neither CreatureData nor ModelState changed on an idle frame"
        );
    }

    #[test]
    fn draw_places_keeps_vertically_pitched_placeable_without_flipping() {
        let mut world = RulesWorld::default();
        let area = world.add(ObjectType::Area, "a", "", 0, paragon_core::math::Vec3::ZERO);
        let sack = world.add(
            ObjectType::Placeable,
            "genip_sack_small",
            "genip_sack_small",
            area,
            Vec3::new(1.0, 2.0, 3.0).core(),
        );
        let pitched_90 = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        world.place_mut(sack).unwrap().load_rotation(pitched_90.core());
        let mut app = drawn_places(world);
        let drawn = crate::scripting::objects::spawn_drawing(
            app.world_mut(),
            sack,
            Transform::from_translation(Vec3::new(1.0, 2.0, 3.0)).with_rotation(pitched_90),
        );
        app.update();
        let rot = app.world().get::<Transform>(drawn).unwrap().rotation;
        assert!(
            rot.dot(pitched_90).abs() > 0.9999,
            "90-degree pitched placeable should not flip: got {rot:?}, expected {pitched_90:?}"
        );
    }
}
