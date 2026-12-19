//! Owned projectiles (creatures and placeables) from the hold node through flight and arrival.

use super::fired::Fired;
use super::{ArrowPhase, ArrowSeen, PROJECTILES, model_of, place_crust};
use crate::creature::model_parts::{CrustHook, WeaponHolder, collect_owner_hooks};
use crate::scripting::ObjectDrawings;
use crate::transforms::node_named;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::{Install, LevelRoot, drawing::DrawModel};
use bevy::math::Affine3A;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::game::effects::projectiles::Projectile;
use paragon_core::scripting::value::OBJECT_INVALID;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::object_table::ObjectId;
use paragon_data::tables::Tables;

/// Scene hierarchy queries shared by [`draw_arrows`] and [`super::fired::draw_fired`] when resolving hold/target
/// hooks and sticking landed projectiles (`CProjectile::StickInTarget` 0x007E79D0).
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct StickQueries<'w, 's> {
    pub(super) children: Query<'w, 's, &'static Children>,
    pub(super) names: Query<'w, 's, &'static Name>,
    pub(super) hooks: Query<'w, 's, &'static CrustHook>,
    pub(super) weapons: Query<'w, 's, (), With<WeaponHolder>>,
    pub(super) globals: Query<'w, 's, &'static GlobalTransform>,
}

/// Arrival pose and target hook inputs for [`stick_in_target`].
pub(super) struct StickRequest {
    pub(super) entity: Entity,
    pub(super) at: Vec3,
    pub(super) rotation: Quat,
    pub(super) target: Option<u32>,
    pub(super) kept: bool,
    pub(super) hook: u32,
}

/// Read-only scene references shared by [`draw_arrows`] and [`super::fired::draw_fired`] when attaching a landed
/// projectile to its target's crust hook (`CProjectile::StickInTarget` 0x007E79D0).
pub(super) struct StickScene<'a, 'w, 's> {
    pub(super) to_level: Affine3A,
    pub(super) objects: &'a ObjectDrawings<'w, 's>,
    pub(super) transforms: &'a bevy::transform::helper::TransformHelper<'w, 's>,
    pub(super) queries: &'a StickQueries<'w, 's>,
}

/// Part of `CProjectile::StickInTarget` (0x007E79D0, called from `CProjectile::Arrive` 0x007E90B0): attaches a landed
/// projectile drawing to `target`'s crust hook `hook` (falling back to hook 1, `GetTargetHookNode` 0x007E6F00 at
/// 0x007E6F4A) with the offset and orientation from `paragon_core::game::effects::projectiles::stick_in_target`.
/// Returns `Some(target_id)` when attached, or `None` when the target has no drawn model or matching hook.
pub(super) fn stick_in_target(
    commands: &mut Commands,
    request: StickRequest,
    scene: &StickScene<'_, '_, '_>,
) -> Option<u32> {
    let target = request.target?;
    let target_entity = scene.objects.entity(target)?;
    let mut target_hooks = Vec::new();
    collect_owner_hooks(
        &mut target_hooks,
        target_entity,
        &scene.queries.children,
        &scene.queries.hooks,
        &scene.queries.weapons,
    );
    let of = |id: u32| {
        target_hooks
            .iter()
            .find_map(|&(h, node)| (u32::from(h) == id).then_some(node))
    };
    let hook = of(request.hook).or_else(|| of(1))?;
    let hook_at = scene.to_level * crate::transforms::world_transform(scene.transforms, hook)?.affine();
    // Its place and turn in the hook (`paragon_core::game::effects::projectiles::stick_in_target`, 0x007E79D0). The
    // model's spawnhook and impacthook as world places where the arrow stands this frame: their places in the arrow's
    // model, turned and moved by its place (its transform is written this frame, its GlobalTransform not yet). `kept`
    // is the attack's result 5 or 3: a stop blocks the shot (core's projectile step), a miss keeps its 3.
    let arrow_at = scene
        .queries
        .globals
        .get(request.entity)
        .ok()
        .map(|g| g.affine().inverse());
    let model_place = |name: &str| {
        let node = node_named(request.entity, name, &scene.queries.children, &scene.queries.names)?;
        let local = arrow_at?.transform_point3(scene.queries.globals.get(node).ok()?.translation());
        Some((request.at + request.rotation * local).core())
    };
    let hooks = model_place("spawnhook")
        .zip(model_place("impacthook"))
        .map(|(spawn, impact)| paragon_core::game::effects::projectiles::StickHooks { spawn, impact });
    let (_, hook_turn, hook_place) = hook_at.to_scale_rotation_translation();
    let (offset, turn) = paragon_core::game::effects::projectiles::stick_in_target(
        hook_turn.core(),
        request.rotation.core(),
        hooks,
        request.kept,
        request.at.core(),
        hook_place.core(),
    );
    let local = Transform::from_translation(offset.glam()).with_rotation(turn.glam());
    commands.entity(request.entity).insert((ChildOf(hook), local));
    Some(target)
}

/// An arrow drawn: whose it is, and whether it has arrived (`Landed` then runs it).
#[derive(Component, Debug)]
pub(super) struct Drawn {
    pub(super) shooter: u32,
    pub(super) key: u32,
    pub(super) row: i32,
    pub(super) flying: bool,
    pub(super) landed: bool,
    /// The creature or object it is stuck in: made a child of its model at its arrival (the exe's +0x441, +0x4C0 the
    /// target).
    pub(super) stuck_in: Option<u32>,
    /// Its crust effect (+0x4AC), 0 for none.
    pub(super) crust: i32,
    /// Its crust effect has been asked for, the frame after its model is made (as a script projectile's, `Fired`).
    pub(super) crust_placed: bool,
}

impl Drawn {
    /// An arrow just drawn, held in the hand or already flying.
    pub(super) fn new(shooter: u32, key: u32, row: i32, crust: i32, flying: bool) -> Self {
        Self {
            shooter,
            key,
            row,
            flying,
            landed: false,
            stuck_in: None,
            crust,
            crust_placed: false,
        }
    }
}

/// The model turned along `heading` with zero roll, matching `CProjectile::UpdateFlying` (0x007E9170):
/// `Quaternion::FromYawPitchRoll(Vector3::ToAngle(dir), Vector3::Elevation(dir), 0.0)`.
pub(super) fn along(heading: Vec3) -> Quat {
    heading.try_normalize().map_or(Quat::IDENTITY, |u| {
        let dir = u.core();
        paragon_core::math::Quat::from_yaw_pitch_roll(dir.to_angle(), dir.elevation(), 0.0).glam()
    })
}

/// Each owned projectile's frame, as its world object stands: made on the owner's hold node (creature `Prop01`/hook or
/// placeable `CrustHook2`, `CProjectile::AttachToHoldNode` 0x007E6F70, `CCPlaceable::OnAnimEventProjectileLoad`
/// 0x00751410), moved in flight, and at its arrival (the messages of the frame) stuck into what it ends on and left to
/// `Landed`.
pub(super) fn draw_arrows(
    mut commands: Commands,
    mut seen: MessageReader<ArrowSeen>,
    projectiles: Query<(&ObjectId, &Projectile, &Place)>,
    install: Res<Install>,
    objects: ObjectDrawings,
    mut drawn: Query<(Entity, &mut Drawn)>,
    fired: Query<&Fired>,
    mut entities: Local<HashMap<(u32, u32), Entity>>,
    mut events: Local<Vec<ArrowSeen>>,
    // The arrows' transforms written, and the target's hook brought up to date (the helper reads every `Transform`):
    // one at a time.
    mut places: ParamSet<(
        Query<&mut Transform, With<Drawn>>,
        bevy::transform::helper::TransformHelper,
    )>,
    stick: StickQueries,
    roots: Query<(Entity, &GlobalTransform), With<LevelRoot>>,
) {
    let Ok((root, root_at)) = roots.single() else {
        return;
    };
    if projectiles.is_empty() && seen.is_empty() {
        return;
    }
    entities.clear();
    for (entity, d) in &drawn {
        entities.entry((d.shooter, d.key)).or_insert(entity);
    }
    events.clear();
    events.extend(owned_projectiles(&objects, &projectiles, &entities, &fired));
    events.extend(seen.read().copied().filter(|ev| {
        !fired.iter().any(|f| f.id == ev.key)
            && (ev.shooter != OBJECT_INVALID || entities.contains_key(&(ev.shooter, ev.key)))
    }));
    if events.is_empty() {
        return;
    }
    let to_level = root_at.affine().inverse();
    for ev in events.drain(..) {
        let found = entities.get(&(ev.shooter, ev.key)).copied();
        let model = || model_of(&install.0, ev.row);
        match ev.phase {
            ArrowPhase::Held { at, caster_hook } => {
                if let Some(entity) = found {
                    if let Ok((_, mut d)) = drawn.get_mut(entity)
                        && !d.crust_placed
                    {
                        place_crust(&mut commands, entity, ev.crust, &mut d.crust_placed);
                    }
                    continue;
                }
                let Some(owner) = objects.entity(ev.shooter) else {
                    continue;
                };
                // Use the same attachment as the launch. A held weapon has its own crust hooks.
                let hand = if caster_hook == 0 {
                    node_named(owner, "Prop01", &stick.children, &stick.names)
                } else {
                    let mut nodes = Vec::new();
                    collect_owner_hooks(&mut nodes, owner, &stick.children, &stick.hooks, &stick.weapons);
                    nodes
                        .into_iter()
                        .find_map(|(id, node)| (i32::from(id) == caster_hook).then_some(node))
                };
                let (Some(hand), Some(model)) = (hand, model()) else {
                    continue;
                };
                let shooter_at = stick
                    .globals
                    .get(owner)
                    .map_or(Vec3::ZERO, |g| to_level.transform_point3(g.translation()));
                // HideLaunch: its alpha 0 until it is released (0x007E8700); off for arrows and bolts.
                let hidden = install
                    .0
                    .worksheet_cell(PROJECTILES, ev.row, "HideLaunch")
                    .ok()
                    .and_then(|c| c.number())
                    .is_some_and(|v| v != 0.0);
                let entity = commands
                    .spawn((
                        Name::new(format!("arrow {model}")),
                        Drawn::new(ev.shooter, ev.key, ev.row, ev.crust, false),
                        Transform::from_translation(at),
                        if hidden {
                            Visibility::Hidden
                        } else {
                            Visibility::default()
                        },
                        DrawModel { model, at: shooter_at },
                        ChildOf(hand),
                    ))
                    .id();
                entities.insert((ev.shooter, ev.key), entity);
            }
            ArrowPhase::Flying { at, heading } | ArrowPhase::Arrived { at, heading, .. } => {
                let rotation = along(heading);
                let place = Transform::from_translation(at).with_rotation(rotation);
                let entity = if let Some(entity) = found {
                    // Detached from the hand at the launch, flying from where it was held (0x007E817A).
                    if let Ok((_, mut d)) = drawn.get_mut(entity) {
                        if !d.flying {
                            d.flying = true;
                            // Start the model's anim 501 (vfxduration) for its emitters and lights.
                            commands.entity(entity).insert((
                                ChildOf(root),
                                Visibility::default(),
                                crate::render::vfx::ModelEffect(model().unwrap_or_default()),
                            ));
                        }
                        if matches!(ev.phase, ArrowPhase::Flying { .. }) && !d.crust_placed {
                            place_crust(&mut commands, entity, ev.crust, &mut d.crust_placed);
                        }
                        if let Ok(mut t) = places.p0().get_mut(entity) {
                            t.set_if_neq(place);
                        }
                    } else {
                        commands.entity(entity).insert((ChildOf(root), place));
                    }
                    entity
                } else {
                    let Some(model) = model() else { continue };
                    let entity = commands
                        .spawn((
                            Name::new(format!("arrow {model}")),
                            Drawn::new(ev.shooter, ev.key, ev.row, ev.crust, true),
                            place,
                            Visibility::default(),
                            DrawModel {
                                model: model.clone(),
                                at,
                            },
                            crate::render::vfx::ModelEffect(model),
                            ChildOf(root),
                        ))
                        .id();
                    entities.insert((ev.shooter, ev.key), entity);
                    entity
                };
                let ArrowPhase::Arrived { target, kept, hook, .. } = ev.phase else {
                    continue;
                };
                if let Ok((_, mut d)) = drawn.get_mut(entity) {
                    d.landed = true;
                }
                commands
                    .entity(entity)
                    .insert(crate::render::vfx::Landed::of_row(&install.0, ev.row));
                let stuck = stick_in_target(
                    &mut commands,
                    StickRequest {
                        entity,
                        at,
                        rotation,
                        target,
                        kept,
                        hook,
                    },
                    &StickScene {
                        to_level,
                        objects: &objects,
                        transforms: &places.p1(),
                        queries: &stick,
                    },
                );
                if let Some(stuck) = stuck
                    && let Ok((_, mut d)) = drawn.get_mut(entity)
                {
                    d.stuck_in = Some(stuck);
                }
            }
        }
    }
}

/// The frame of each projectile whose owner has a drawn model (creature or placeable) or that is already tracked as
/// [`Drawn`], as its world object stands: held at its owner's hold node (`CProjectile::AttachToHoldNode` 0x007E6F70)
/// or in flight.
fn owned_projectiles<'a>(
    objects: &'a ObjectDrawings<'_, '_>,
    projectiles: &'a Query<(&ObjectId, &Projectile, &Place)>,
    entities: &'a HashMap<(u32, u32), Entity>,
    fired: &'a Query<&Fired>,
) -> impl Iterator<Item = ArrowSeen> + 'a {
    use paragon_core::game::effects::projectiles::{Phase, attach_to_hold_node};
    projectiles.iter().filter_map(|(&ObjectId(id), p, place)| {
        if fired.iter().any(|f| f.id == id) {
            return None;
        }
        if !entities.contains_key(&(p.owner, id)) && objects.entity(p.owner).is_none() {
            return None;
        }
        let phase = match p.phase {
            Phase::Held => ArrowPhase::Held {
                at: attach_to_hold_node(p.offset).glam(),
                caster_hook: p.caster_hook,
            },
            Phase::Flying => ArrowPhase::Flying {
                at: place.position.glam(),
                heading: Some(p.flying.heading().glam())
                    .filter(|h| *h != Vec3::ZERO)
                    .unwrap_or(Vec3::Y),
            },
            Phase::Removed => return None,
        };
        Some(ArrowSeen {
            shooter: p.owner,
            key: id,
            row: p.kind,
            crust: p.crust,
            phase,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scripting::objects::spawn_drawing;
    use paragon_core::game::effects::projectiles::Phase;
    use paragon_core::world::state::object::ObjectType;

    /// `CCPlaceable::OnAnimEventProjectileLoad` (0x00751410) leaves `casterHook = 2` (`CrustHook2`), and
    /// `CProjectile::AttachToHoldNode` (0x007E6F70) attaches the held projectile to the placeable's hook 2 before
    /// detaching into flight and sticking in its target on arrival (`CProjectile::StickInTarget` 0x007E79D0).
    #[test]
    fn placeable_projectile_is_held_at_caster_hook_then_flies_and_sticks_in_target() {
        use crate::scripting::install_data::test_table;
        use paragon_formats::gda::Cell::{Float, Int, Text};
        use std::sync::Arc;

        let install =
            paragon_assets::Index::build(&std::env::temp_dir().join("paragon-placeable-projectile"), None, None)
                .unwrap();
        install.add_virtual_file(
            "base",
            "m2da_base.gda",
            test_table(&["ID", "Worksheet"], &[&[Int(4), Text("prj_".into())]]),
        );
        install.add_virtual_file(
            "base",
            "prj_base.gda",
            test_table(
                &["ID", "ModelName", "HideLaunch", "ImpactTimeout"],
                &[&[Int(1), Text("w_blt_ballista".into()), Int(0), Float(5.0)]],
            ),
        );
        let mut app = App::new();
        app.insert_resource(Install(Arc::new(install)))
            .add_message::<ArrowSeen>()
            .add_systems(Update, draw_arrows);
        let ecs = app.world_mut();
        let world = paragon_core::world::World::install(ecs);
        let area = world.add(ObjectType::Area, "", "", world.module(), default());
        let ballista = world.add(ObjectType::Placeable, "ballista", "", area, default());
        let target = world.add(ObjectType::Creature, "victim", "", area, default());
        let bolt = world.add(ObjectType::Projectile, "", "", area, default());
        world.insert_part(
            bolt,
            Projectile {
                owner: ballista,
                kind: 1,
                ..default()
            },
        );
        let root = ecs
            .spawn((LevelRoot, Transform::IDENTITY, GlobalTransform::IDENTITY))
            .id();
        let ballista_draw = spawn_drawing(
            ecs,
            ballista,
            (Transform::IDENTITY, GlobalTransform::IDENTITY, ChildOf(root)),
        );
        let hold_hook = ecs
            .spawn((
                CrustHook(2),
                Transform::IDENTITY,
                GlobalTransform::IDENTITY,
                ChildOf(ballista_draw),
            ))
            .id();
        let target_draw = spawn_drawing(
            ecs,
            target,
            (Transform::IDENTITY, GlobalTransform::IDENTITY, ChildOf(root)),
        );
        let target_hook = ecs
            .spawn((
                CrustHook(1),
                Transform::IDENTITY,
                GlobalTransform::IDENTITY,
                ChildOf(target_draw),
            ))
            .id();

        // Phase::Held attaches the bolt under the ballista's CrustHook(2).
        app.update();
        let (entity, drawn, parent) = app
            .world_mut()
            .query::<(Entity, &Drawn, &ChildOf)>()
            .single(app.world())
            .unwrap();
        assert_eq!((drawn.shooter, drawn.key, drawn.flying), (ballista, bolt, false));
        assert_eq!(parent.parent(), hold_hook);

        // Phase::Flying detaches from the hold node to LevelRoot.
        paragon_core::world::World::from_ecs_mut(app.world_mut())
            .projectile_mut(bolt)
            .unwrap()
            .phase = Phase::Flying;
        app.update();
        assert!(app.world().get::<Drawn>(entity).unwrap().flying);
        assert_eq!(app.world().get::<ChildOf>(entity).unwrap().parent(), root);

        // Arrival sticks the bolt into the target's CrustHook(1).
        paragon_core::world::World::from_ecs_mut(app.world_mut())
            .projectile_mut(bolt)
            .unwrap()
            .phase = Phase::Removed;
        app.world_mut().write_message(ArrowSeen {
            shooter: ballista,
            key: bolt,
            row: 1,
            crust: 0,
            phase: ArrowPhase::Arrived {
                at: Vec3::new(2.0, 0.0, 1.0),
                heading: Vec3::X,
                target: Some(target),
                kept: false,
                hook: 1,
            },
        });
        app.update();
        let drawn = app.world().get::<Drawn>(entity).unwrap();
        assert!(drawn.landed);
        assert_eq!(drawn.stuck_in, Some(target));
        assert_eq!(app.world().get::<ChildOf>(entity).unwrap().parent(), target_hook);
    }
}
