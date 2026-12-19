//! Creature projectiles from the hold node through flight and arrival.

use super::{ArrowPhase, ArrowSeen, PROJECTILES, model_of, place_crust};
use crate::creature::model_parts::{CrustHook, WeaponHolder, collect_owner_hooks};
use crate::scripting::ObjectDrawings;
use crate::transforms::node_named;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::{Install, LevelRoot, drawing::DrawModel};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::game::effects::projectiles::Projectile;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::{ObjectId, Objects};
use paragon_data::tables::Tables;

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

/// Each creature's projectile's frame, as its world object stands: made in the hand, moved in flight, and at its
/// arrival (the messages of the frame) put into what it ends on and left to `Landed`.
pub(super) fn draw_arrows(
    mut commands: Commands,
    mut seen: MessageReader<ArrowSeen>,
    projectiles: Query<(&ObjectId, &Projectile, &Place)>,
    owners: Query<&Object>,
    table: Res<Objects>,
    install: Res<Install>,
    objects: ObjectDrawings,
    mut drawn: Query<(Entity, &mut Drawn)>,
    mut entities: Local<HashMap<(u32, u32), Entity>>,
    // The arrows' transforms written, and the target's hook brought up to date (the helper reads every `Transform`):
    // one at a time.
    mut places: ParamSet<(
        Query<&mut Transform, With<Drawn>>,
        bevy::transform::helper::TransformHelper,
    )>,
    (children, names, hooks, weapons, globals, roots): (
        Query<&Children>,
        Query<&Name>,
        Query<&CrustHook>,
        Query<(), With<WeaponHolder>>,
        Query<&GlobalTransform>,
        Query<(Entity, &GlobalTransform), With<LevelRoot>>,
    ),
) {
    let Ok((root, root_at)) = roots.single() else {
        return;
    };
    let mut events = creatures_projectiles(&table, &projectiles, &owners)
        .chain(seen.read().copied())
        .peekable();
    if events.peek().is_none() {
        return;
    }
    let to_level = root_at.affine().inverse();
    entities.clear();
    for (entity, d) in &drawn {
        entities.entry((d.shooter, d.key)).or_insert(entity);
    }
    for ev in events {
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
                    node_named(owner, "Prop01", &children, &names)
                } else {
                    let mut nodes = Vec::new();
                    collect_owner_hooks(&mut nodes, owner, &children, &hooks, &weapons);
                    nodes
                        .into_iter()
                        .find_map(|(id, node)| (i32::from(id) == caster_hook).then_some(node))
                };
                let (Some(hand), Some(model)) = (hand, model()) else {
                    continue;
                };
                let shooter_at = globals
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
                // Stuck in the object it ends on: a child of its model at its hook (+0x4A8, picked at its load by
                // `projectile_manager::start_hook`); a model without that hook gives hook 1, CrustHook1
                // (0x007E6F4A); none, and it is not attached: 0x007E7A12. The hook's world place and turn are
                // brought up to date before they are read (`StickInTarget` 0x007E79D0 calls
                // `UpdateAndGetWorldRotation` 0x0055DB10, and the attachment's update `EnsureTransformsUpdated` on
                // the node it hangs from): a target drawn or moved this frame gives its hook where it stands
                // ([`crate::transforms::world_transform`]).
                let Some(hook) = target
                    .and_then(|t| objects.entity(t))
                    .and_then(|e| {
                        let mut target_hooks = Vec::new();
                        collect_owner_hooks(&mut target_hooks, e, &children, &hooks, &weapons);
                        let of = |id: u32| {
                            target_hooks
                                .iter()
                                .find_map(|&(h, node)| (u32::from(h) == id).then_some(node))
                        };
                        of(hook).or_else(|| of(1))
                    })
                    .and_then(|h| {
                        crate::transforms::world_transform(&places.p1(), h).map(|g| (h, to_level * g.affine()))
                    })
                else {
                    continue;
                };
                let (hook, hook_at) = hook;
                if let Ok((_, mut d)) = drawn.get_mut(entity) {
                    d.stuck_in = target;
                }
                // Its place and turn in the hook (`paragon_core::game::effects::projectiles::stick_in_target`,
                // 0x007E79D0). The model's spawnhook and impacthook as world places where the arrow stands this
                // frame: their places in the arrow's model, turned and moved by its place (its transform is written
                // this frame, its GlobalTransform not yet). `kept` is the attack's result 5 or 3: a stop blocks the
                // shot (core's projectile step), a miss keeps its 3.
                let arrow_at = globals.get(entity).ok().map(|g| g.affine().inverse());
                let model_place = |name: &str| {
                    let node = node_named(entity, name, &children, &names)?;
                    let local = arrow_at?.transform_point3(globals.get(node).ok()?.translation());
                    Some((at + rotation * local).core())
                };
                let hooks = model_place("spawnhook")
                    .zip(model_place("impacthook"))
                    .map(|(spawn, impact)| paragon_core::game::effects::projectiles::StickHooks { spawn, impact });
                let (_, hook_turn, hook_place) = hook_at.to_scale_rotation_translation();
                let (offset, turn) = paragon_core::game::effects::projectiles::stick_in_target(
                    hook_turn.core(),
                    rotation.core(),
                    hooks,
                    kept,
                    at.core(),
                    hook_place.core(),
                );
                let local = Transform::from_translation(offset.glam()).with_rotation(turn.glam());
                commands.entity(entity).insert((ChildOf(hook), local));
            }
        }
    }
}

/// The frame of each projectile a creature owns, as its world object stands: held at its owner's hand, or in flight.
fn creatures_projectiles<'a>(
    table: &'a Objects,
    projectiles: &'a Query<(&ObjectId, &Projectile, &Place)>,
    owners: &'a Query<&Object>,
) -> impl Iterator<Item = ArrowSeen> + 'a {
    use paragon_core::game::effects::projectiles::{Phase, attach_to_hold_node};
    projectiles.iter().filter_map(|(&ObjectId(id), p, place)| {
        if owners.get(table.entity(p.owner)?).ok()?.kind != ObjectType::Creature {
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
