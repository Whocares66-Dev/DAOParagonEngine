//! Room-owned materials and their darkness fades.

use super::{RoomMember, RoomNode, RoomVisibility};
use crate::render::glow::compose_tint;
use crate::render::material::{character::DaoCharacter, static_mesh::StaticInstances};
use crate::render::render_path::{PathMaterials, Vanilla};
use crate::world::level::lights::LevelLights;
use bevy::asset::{UntypedAssetId, UntypedHandle};
use bevy::ecs::system::SystemParam;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use paragon_core::world::rooms::room_shown;

/// Tracks a room member whose shared `DaoCharacter` or `StandardMaterial` was bound to a room-owned copy.
/// Stores the bound handle ID (so graphics-detail family switches re-enroll immediately) and the original shared
/// handle (so lit rooms restore material sharing).
#[derive(Component)]
#[component(storage = "SparseSet")]
pub(super) struct RoomBound {
    bound: UntypedAssetId,
    original: Vanilla,
}

/// The clones of a room's non-static materials that carry its darkness (`DaoStatic` writes per-instance tint directly
/// into `StaticInstances` with zero material cloning).
enum RoomMaterial {
    Character(AssetId<DaoCharacter>, Vec4),
    Standard(AssetId<StandardMaterial>, LinearRgba, LinearRgba),
}

#[derive(Default)]
struct RoomMaterials {
    copies: Vec<RoomMaterial>,
    applied: Option<f32>,
}

#[derive(Default)]
struct RoomMaterialCopies {
    copies: HashMap<(i32, UntypedAssetId), UntypedHandle>,
    by_room: HashMap<i32, RoomMaterials>,
}

/// A room's own copies of non-static materials its meshes use (a material is shared by rooms, a darkness is a room's),
/// its indexed room members, and the darkness last given to each room's static and cloned meshes.
#[derive(Resource, Default)]
pub(crate) struct RoomLook {
    materials: RoomMaterialCopies,
    applied_dark: HashMap<i32, f32>,
    room_members: HashMap<i32, Vec<Entity>>,
    entity_room: HashMap<Entity, i32>,
    indexed: bool,
    level: String,
}

impl RoomLook {
    /// Drops all room-cloned material handles so a level teardown releases its material assets even when reloading the
    /// same level name.
    pub(crate) fn clear(&mut self) {
        self.materials.copies.clear();
        self.materials.by_room.clear();
        self.applied_dark.clear();
        self.room_members.clear();
        self.entity_room.clear();
        self.indexed = false;
        self.level.clear();
    }
}

#[derive(Default)]
pub(super) struct ApplyRoomScratch {
    changed_rooms: HashSet<i32>,
    dirty_entities: Vec<(Entity, i32)>,
}

#[derive(SystemParam)]
pub(super) struct RoomMemberQueries<'w, 's> {
    set: ParamSet<
        'w,
        's,
        (
            Query<
                'w,
                's,
                (
                    Entity,
                    &'static RoomMember,
                    &'static mut PathMaterials,
                    Option<&'static RoomBound>,
                ),
            >,
            Query<
                'w,
                's,
                (Entity, &'static RoomMember),
                (With<PathMaterials>, Or<(Changed<RoomMember>, Changed<PathMaterials>)>),
            >,
        ),
    >,
    removed: RemovedComponents<'w, 's, RoomMember>,
}

fn vanilla_id(vanilla: &Vanilla) -> Option<UntypedAssetId> {
    match vanilla {
        Vanilla::Character(h) => Some(h.id().untyped()),
        Vanilla::Standard(h) => Some(h.id().untyped()),
        _ => None,
    }
}

fn apply_member(
    commands: &mut Commands,
    vis: &RoomVisibility,
    materials_cache: &mut RoomMaterialCopies,
    instances: &mut Option<ResMut<StaticInstances>>,
    assets: (&mut Assets<DaoCharacter>, &mut Assets<StandardMaterial>),
    (entity, member, mut materials, bound): (Entity, &RoomMember, Mut<PathMaterials>, Option<&RoomBound>),
) {
    let room = member.0;
    let d = vis.dark_of(room);
    if matches!(materials.vanilla, Vanilla::Static(_))
        && let Some(tag) = materials.instance
    {
        if let Some(instances) = instances.as_deref_mut() {
            instances.set_tint_alpha(tag, d);
        }
        if bound.is_some() {
            commands.entity(entity).remove::<RoomBound>();
        }
        return;
    }

    let current_id = vanilla_id(&materials.vanilla);
    let is_bound = bound.is_some_and(|b| current_id == Some(b.bound));
    if d <= 0.0 {
        if let Some(bound) = bound
            && is_bound
        {
            materials.vanilla = bound.original.clone();
            commands.entity(entity).remove::<RoomBound>();
        }
        return;
    }
    if !room_shown(d) {
        // RoomNode is Visibility::Hidden when d == 1.0: do not clone materials for unseen rooms.
        return;
    }
    if is_bound {
        return;
    }
    let original = materials.vanilla.clone();
    let copy = match &original {
        Vanilla::Character(h) => character_copy(materials_cache, assets.0, room, h).map(Vanilla::Character),
        Vanilla::Standard(h) => standard_copy(materials_cache, assets.1, room, h).map(Vanilla::Standard),
        _ => None,
    };
    if let Some(copy) = copy {
        let bound_id = vanilla_id(&copy).expect("room copy has asset id");
        materials.vanilla = copy;
        commands.entity(entity).insert(RoomBound {
            bound: bound_id,
            original,
        });
        if let Some(room_materials) = materials_cache.by_room.get_mut(&room) {
            room_materials.applied = None;
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn apply_rooms(
    mut commands: Commands,
    vis: Res<RoomVisibility>,
    mut look: ResMut<RoomLook>,
    lights: Option<ResMut<LevelLights>>,
    mut instances: Option<ResMut<StaticInstances>>,
    mut nodes: Query<(&RoomNode, &mut Visibility)>,
    mut member_queries: RoomMemberQueries,
    mut characters: ResMut<Assets<DaoCharacter>>,
    mut standards: ResMut<Assets<StandardMaterial>>,
    mut scratch: Local<ApplyRoomScratch>,
) {
    let look = look.bypass_change_detection();
    if look.level != vis.level {
        look.level.clone_from(&vis.level);
        look.materials.copies.clear();
        look.materials.by_room.clear();
        look.applied_dark.clear();
        look.room_members.clear();
        look.entity_room.clear();
        look.indexed = false;
    }
    // Show(darkness != 1) of each room (`CRoom::ApplyDarknessLevel` 0x005D2800 from `CRoom::UpdateDarkness`
    // 0x005D2DF0): both the room's drawable hierarchy and its dynamic layout lights (`CRoom::Show` 0x005D2360).
    for (node, mut visibility) in &mut nodes {
        let wanted = if room_shown(vis.dark_of(node.0)) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *visibility != wanted {
            *visibility = wanted;
        }
    }
    if let Some(mut lights) = lights
        && lights
            .bypass_change_detection()
            .scene
            .manager
            .sync_room_shown(|room| room_shown(vis.dark_of(room)))
    {
        lights.set_changed();
    }

    let ApplyRoomScratch {
        changed_rooms,
        dirty_entities,
    } = &mut *scratch;
    changed_rooms.clear();
    for &room in vis.dark.keys() {
        let d = vis.dark_of(room);
        if look.applied_dark.get(&room).copied() != Some(d) {
            look.applied_dark.insert(room, d);
            changed_rooms.insert(room);
        }
    }
    look.applied_dark.retain(|&room, &mut prev| {
        if vis.dark.contains_key(&room) {
            return true;
        }
        let d = vis.dark_of(room);
        if prev != d {
            changed_rooms.insert(room);
        }
        false
    });

    // Apply per-instance darkness directly to `DaoStatic` rows (zero cloning), and lazily bind/restore `DaoCharacter`
    // and `StandardMaterial` room copies only while a room is visibly dimmed (`0 < d < 1`). Visit only newly changed
    // members and the rooms whose darkness actually changed.
    if look.indexed {
        for entity in member_queries.removed.read() {
            if let Some(prev) = look.entity_room.remove(&entity)
                && let Some(list) = look.room_members.get_mut(&prev)
                && let Some(pos) = list.iter().position(|&e| e == entity)
            {
                list.swap_remove(pos);
            }
        }
        dirty_entities.clear();
        for (entity, member) in &member_queries.set.p1() {
            dirty_entities.push((entity, member.0));
        }
        for &(entity, room) in dirty_entities.iter() {
            match look.entity_room.insert(entity, room) {
                Some(prev) if prev == room => {}
                Some(prev) => {
                    if let Some(list) = look.room_members.get_mut(&prev)
                        && let Some(pos) = list.iter().position(|&e| e == entity)
                    {
                        list.swap_remove(pos);
                    }
                    look.room_members.entry(room).or_default().push(entity);
                }
                None => {
                    look.room_members.entry(room).or_default().push(entity);
                }
            }
        }
        if !dirty_entities.is_empty() || !changed_rooms.is_empty() {
            let mut members = member_queries.set.p0();
            for &(entity, room) in dirty_entities.iter() {
                if changed_rooms.contains(&room) {
                    continue;
                }
                if let Ok(item) = members.get_mut(entity) {
                    apply_member(
                        &mut commands,
                        &vis,
                        &mut look.materials,
                        &mut instances,
                        (&mut characters, &mut standards),
                        item,
                    );
                }
            }
            for &room in changed_rooms.iter() {
                if let Some(entities) = look.room_members.get_mut(&room) {
                    entities.retain(|&entity| {
                        if let Ok(item) = members.get_mut(entity) {
                            apply_member(
                                &mut commands,
                                &vis,
                                &mut look.materials,
                                &mut instances,
                                (&mut characters, &mut standards),
                                item,
                            );
                            true
                        } else {
                            look.entity_room.remove(&entity);
                            false
                        }
                    });
                }
            }
        }
    } else {
        look.room_members.clear();
        look.entity_room.clear();
        let _ = member_queries.removed.read().count();
        let mut members = member_queries.set.p0();
        for item in &mut members {
            let (entity, room) = (item.0, item.1.0);
            look.entity_room.insert(entity, room);
            look.room_members.entry(room).or_default().push(entity);
            apply_member(
                &mut commands,
                &vis,
                &mut look.materials,
                &mut instances,
                (&mut characters, &mut standards),
                item,
            );
        }
        look.indexed = true;
    }

    // Each room's darkness, to its non-static copies.
    for (&room, materials) in &mut look.materials.by_room {
        let d = vis.dark_of(room);
        if materials.applied == Some(d) {
            continue;
        }
        materials.applied = Some(d);
        for copy in &materials.copies {
            match *copy {
                RoomMaterial::Character(id, authored_tint) => {
                    let tint = compose_tint(authored_tint, Vec3::ZERO, d);
                    let tint_bits = tint.to_array().map(f32::to_bits);
                    if characters
                        .get(id)
                        .is_some_and(|m| m.params.tint.to_array().map(f32::to_bits) != tint_bits)
                        && let Some(mut m) = characters.get_mut(id)
                    {
                        m.params.tint = tint;
                    }
                }
                RoomMaterial::Standard(id, base, emissive) => {
                    let k = 1.0 - d;
                    let base_color =
                        Color::LinearRgba(LinearRgba::new(base.red * k, base.green * k, base.blue * k, base.alpha));
                    let emissive =
                        LinearRgba::new(emissive.red * k, emissive.green * k, emissive.blue * k, emissive.alpha);
                    let Some(original) = standards.get(id) else { continue };
                    let base_changed = original.base_color != base_color;
                    let emissive_changed = original.emissive != emissive;
                    if (base_changed || emissive_changed)
                        && let Some(mut m) = standards.get_mut(id)
                    {
                        if base_changed {
                            m.base_color = base_color;
                        }
                        if emissive_changed {
                            m.emissive = emissive;
                        }
                    }
                }
            }
        }
    }
}

fn character_copy(
    materials: &mut RoomMaterialCopies,
    characters: &mut Assets<DaoCharacter>,
    room: i32,
    from: &Handle<DaoCharacter>,
) -> Option<Handle<DaoCharacter>> {
    let id = from.id();
    let key = (room, id.untyped());
    if let Some(found) = materials.copies.get(&key) {
        return Some(found.clone().typed());
    }
    let original = characters.get(id)?.clone();
    let authored_tint = original.params.tint;
    let handle = characters.add(original);
    materials.copies.insert(key, handle.clone().untyped());
    materials
        .by_room
        .entry(room)
        .or_default()
        .copies
        .push(RoomMaterial::Character(handle.id(), authored_tint));
    Some(handle)
}

fn standard_copy(
    materials: &mut RoomMaterialCopies,
    standards: &mut Assets<StandardMaterial>,
    room: i32,
    from: &Handle<StandardMaterial>,
) -> Option<Handle<StandardMaterial>> {
    let id = from.id();
    let key = (room, id.untyped());
    if let Some(found) = materials.copies.get(&key) {
        return Some(found.clone().typed());
    }
    let original = standards.get(id)?.clone();
    let base = original.base_color.to_linear();
    let emissive = original.emissive;
    let handle = standards.add(original);
    materials.copies.insert(key, handle.clone().untyped());
    materials
        .by_room
        .entry(room)
        .or_default()
        .copies
        .push(RoomMaterial::Standard(handle.id(), base, emissive));
    Some(handle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::material::static_mesh::{DaoStatic, StaticInstance};
    use bevy::asset::{AssetEvent, AssetPlugin};
    use bevy::ecs::message::Messages;
    use paragon_core::world::rooms::SineFade;

    #[test]
    fn a_new_room_member_is_dimmed_without_dirtying_existing_materials() {
        let mut app = App::new();
        app.add_plugins(AssetPlugin::default())
            .init_asset::<StandardMaterial>()
            .init_resource::<Assets<DaoCharacter>>()
            .init_resource::<RoomLook>()
            .insert_resource(RoomVisibility(paragon_core::world::rooms::RoomVisibility {
                engaged: true,
                dark: [(1, SineFade::settled(0.5))].into_iter().collect(),
                ..default()
            }))
            .add_systems(Update, apply_rooms);
        let spawn_member = |world: &mut World| {
            let handle = world.resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial {
                base_color: Color::linear_rgb(0.8, 0.4, 0.2),
                ..default()
            });
            world
                .spawn((RoomMember(1), PathMaterials::new(Vanilla::Standard(handle), None)))
                .id()
        };
        let dimmed_material = |world: &World, member| {
            let Vanilla::Standard(handle) = &world.get::<PathMaterials>(member).unwrap().vanilla else {
                panic!("expected a standard material");
            };
            let asset = world.resource::<Assets<StandardMaterial>>().get(handle).unwrap();
            assert_eq!(asset.base_color, Color::linear_rgb(0.4, 0.2, 0.1));
            handle.id()
        };

        let first = spawn_member(app.world_mut());
        app.update();
        let first_id = dimmed_material(app.world(), first);
        let mut events = app
            .world()
            .resource::<Messages<AssetEvent<StandardMaterial>>>()
            .get_cursor_current();

        let second = spawn_member(app.world_mut());
        app.update();
        assert_ne!(dimmed_material(app.world(), second), first_id);
        assert!(
            events
                .read(app.world().resource::<Messages<AssetEvent<StandardMaterial>>>())
                .all(|event| !matches!(event, AssetEvent::Modified { id } if *id == first_id))
        );
    }

    #[test]
    fn static_room_members_use_instance_tint_without_cloning_and_hidden_rooms_skip_cloning() {
        let mut app = App::new();
        app.add_plugins(AssetPlugin::default())
            .init_asset::<StandardMaterial>()
            .init_resource::<Assets<DaoStatic>>()
            .init_resource::<Assets<DaoCharacter>>()
            .init_resource::<StaticInstances>()
            .init_resource::<RoomLook>()
            .insert_resource(RoomVisibility(paragon_core::world::rooms::RoomVisibility {
                engaged: true,
                dark: [
                    (1, SineFade::settled(0.5)),
                    (2, SineFade::settled(1.0)), // NeverSeen -> hidden, must not clone
                ]
                .into_iter()
                .collect(),
                ..default()
            }))
            .add_systems(Update, apply_rooms);

        let tag = app
            .world_mut()
            .resource_mut::<StaticInstances>()
            .add_indexed(StaticInstance::default(), []);
        let static_handle = Handle::<DaoStatic>::default();
        let static_entity = app
            .world_mut()
            .spawn((
                RoomMember(1),
                PathMaterials::new(Vanilla::Static(static_handle.clone()), Some(tag)),
            ))
            .id();
        let hidden_std = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial {
                base_color: Color::linear_rgb(0.8, 0.4, 0.2),
                ..default()
            });
        let hidden_entity = app
            .world_mut()
            .spawn((
                RoomMember(2),
                PathMaterials::new(Vanilla::Standard(hidden_std.clone()), None),
            ))
            .id();

        app.update();
        assert!(
            matches!(&app.world().get::<PathMaterials>(static_entity).unwrap().vanilla, Vanilla::Static(h) if *h == static_handle),
            "DaoStatic room member must keep its shared material handle"
        );
        let row = app.world().resource::<StaticInstances>().row_bytes(tag);
        let alpha = f32::from_ne_bytes(row[236..240].try_into().unwrap());
        assert!((alpha - crate::render::frame_space::tint_divide_alpha_factor(0.5)).abs() < 1e-6);
        assert!(
            matches!(&app.world().get::<PathMaterials>(hidden_entity).unwrap().vanilla, Vanilla::Standard(h) if *h == hidden_std),
            "hidden room (darkness == 1.0) must not clone StandardMaterial"
        );
        assert!(app.world().get::<RoomBound>(hidden_entity).is_none());
    }

    #[test]
    fn apply_rooms_hides_and_restores_room_dynamic_lights_without_touching_static_lamps() {
        use crate::render::lights::light_level_meshes;
        use crate::render::material::static_mesh::DynamicLights;
        use crate::world::level::LevelRoot;
        use crate::world::level::lights::{LevelLamp, LevelLights};
        use paragon_core::rendering::lights::manager::{Flicker, ListKind};
        use paragon_core::rendering::lights::node::Body;

        let lamp = |at: Vec3, is_static: bool, room: Option<i32>| LevelLamp {
            at,
            colour: Vec3::ONE,
            radius: 10.0,
            version: 0,
            is_static,
            room,
            flicker: Flicker::default(),
        };
        // Room 1 has a dynamic level lamp; room 2 has dynamic and static level lamps plus dynamic and static figure
        // lamps whose reach crosses into room 1.
        let level_lights = LevelLights::of_lamps(
            vec![
                lamp(Vec3::new(1.0, 0.0, 0.0), false, Some(1)),
                lamp(Vec3::new(2.0, 0.0, 0.0), false, Some(2)),
                lamp(Vec3::new(3.0, 0.0, 0.0), true, Some(2)),
            ],
            vec![
                lamp(Vec3::new(4.0, 0.0, 0.0), false, Some(2)),
                lamp(Vec3::new(5.0, 0.0, 0.0), true, Some(2)),
            ],
            3,
        );
        let mut app = App::new();
        app.add_plugins(AssetPlugin::default())
            .init_asset::<StandardMaterial>()
            .init_resource::<Assets<DaoCharacter>>()
            .init_resource::<RoomLook>()
            .init_resource::<DynamicLights>()
            .insert_resource(level_lights)
            .insert_resource(RoomVisibility(paragon_core::world::rooms::RoomVisibility {
                engaged: true,
                dark: [(1, SineFade::settled(0.0)), (2, SineFade::settled(1.0))]
                    .into_iter()
                    .collect(),
                ..default()
            }))
            .add_systems(Update, (apply_rooms, (|| Vec::new()).pipe(light_level_meshes)).chain());
        app.world_mut().spawn((LevelRoot, GlobalTransform::default()));

        // Frame 1: room 2 is never seen (darkness 1.0) -> only room 1's dynamic lamp is collected; room 2's static
        // lamp remains shown while its dynamic level and figure lamps are hidden.
        app.update();
        let collected = app.world().resource::<DynamicLights>().lights();
        assert_eq!(collected.len(), 1);
        assert_eq!(collected[0].pos_reach.truncate(), Vec3::new(1.0, 0.0, 0.0));
        {
            let lights = app.world().resource::<LevelLights>();
            let in_room_2 = Body {
                centre: paragon_core::math::Vec3::new(2.0, 0.0, 0.0),
                radius: 0.5,
                room: Some(2),
                second_room: None,
            };
            let reaching: Vec<_> = lights.scene.figure_points(&in_room_2, None).collect();
            assert_eq!(
                reaching.len(),
                1,
                "only room 2's static figure lamp reaches when hidden"
            );
            assert!(reaching[0].1.point().unwrap().is_static);
            let lvl_static = lights.scene.manager.list(ListKind::LevelStatic)[0];
            assert!(lights.scene.manager.light(lvl_static).unwrap().shown);
            let fig_dyn = lights.scene.manager.list(ListKind::FigureDynamic)[0];
            assert!(!lights.scene.manager.light(fig_dyn).unwrap().shown);
        }

        // Unchanged frame must not dirty LevelLights.
        let tick = app.world().resource_ref::<LevelLights>().last_changed();
        app.update();
        assert_eq!(app.world().resource_ref::<LevelLights>().last_changed(), tick);

        // Room 2 becomes seen-before (darkness 0.7 -> CRoom::Show(true)): its dynamic level and figure lamps return.
        app.world_mut()
            .resource_mut::<RoomVisibility>()
            .0
            .dark
            .insert(2, SineFade::settled(0.7));
        app.update();
        assert_eq!(app.world().resource::<DynamicLights>().lights().len(), 2);
        let lights = app.world().resource::<LevelLights>();
        let fig_dyn = lights.scene.manager.list(ListKind::FigureDynamic)[0];
        assert!(lights.scene.manager.light(fig_dyn).unwrap().shown);
        let in_room_2 = Body {
            centre: paragon_core::math::Vec3::new(2.0, 0.0, 0.0),
            radius: 0.5,
            room: Some(2),
            second_room: None,
        };
        assert_eq!(lights.scene.figure_points(&in_room_2, None).count(), 2);
    }

    #[test]
    fn fading_one_room_only_updates_that_rooms_static_members() {
        let mut app = App::new();
        app.add_plugins(AssetPlugin::default())
            .init_asset::<StandardMaterial>()
            .init_resource::<Assets<DaoStatic>>()
            .init_resource::<Assets<DaoCharacter>>()
            .init_resource::<StaticInstances>()
            .init_resource::<RoomLook>()
            .insert_resource(RoomVisibility(paragon_core::world::rooms::RoomVisibility {
                engaged: true,
                dark: [(1, SineFade::settled(0.5)), (2, SineFade::settled(0.5))]
                    .into_iter()
                    .collect(),
                ..default()
            }))
            .add_systems(Update, apply_rooms);

        let tag_room1 = app
            .world_mut()
            .resource_mut::<StaticInstances>()
            .add_indexed(StaticInstance::default(), []);
        let tag_room2 = app
            .world_mut()
            .resource_mut::<StaticInstances>()
            .add_indexed(StaticInstance::default(), []);
        let static_handle = Handle::<DaoStatic>::default();
        app.world_mut().spawn((
            RoomMember(1),
            PathMaterials::new(Vanilla::Static(static_handle.clone()), Some(tag_room1)),
        ));
        app.world_mut().spawn((
            RoomMember(2),
            PathMaterials::new(Vanilla::Static(static_handle.clone()), Some(tag_room2)),
        ));

        let alpha_of = |app: &App, tag: u32| {
            let row = app.world().resource::<StaticInstances>().row_bytes(tag);
            f32::from_ne_bytes(row[236..240].try_into().unwrap())
        };
        let factor = crate::render::frame_space::tint_divide_alpha_factor;

        app.update();
        assert!((alpha_of(&app, tag_room1) - factor(0.5)).abs() < 1e-6);
        assert!((alpha_of(&app, tag_room2) - factor(0.5)).abs() < 1e-6);

        // Write a sentinel alpha to room 2's static row, then fade ONLY room 1: room 2's member
        // must not be revisited while room 1 updates.
        app.world_mut()
            .resource_mut::<StaticInstances>()
            .set_tint_alpha(tag_room2, 0.25);
        app.world_mut()
            .resource_mut::<RoomVisibility>()
            .0
            .dark
            .insert(1, SineFade::settled(0.3));
        app.update();
        assert!((alpha_of(&app, tag_room1) - factor(0.3)).abs() < 1e-6);
        assert!(
            (alpha_of(&app, tag_room2) - factor(0.25)).abs() < 1e-6,
            "unchanged room 2 static member must not be revisited when only room 1 fades"
        );

        // When room 2 later fades, its static member updates immediately.
        app.world_mut()
            .resource_mut::<RoomVisibility>()
            .0
            .dark
            .insert(2, SineFade::settled(0.8));
        app.update();
        assert!((alpha_of(&app, tag_room2) - factor(0.8)).abs() < 1e-6);

        // Newly spawned static members in a settled room still receive that room's darkness.
        let late_tag = app
            .world_mut()
            .resource_mut::<StaticInstances>()
            .add_indexed(StaticInstance::default(), []);
        app.world_mut().spawn((
            RoomMember(2),
            PathMaterials::new(Vanilla::Static(static_handle), Some(late_tag)),
        ));
        app.update();
        assert!((alpha_of(&app, late_tag) - factor(0.8)).abs() < 1e-6);
    }
}
