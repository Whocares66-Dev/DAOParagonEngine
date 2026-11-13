//! A ranged attack's arrow drawn as the engine's `CProjectile` draws it (DAOLib dev/EFFECTS.md, "5. A projectile at
//! impact"; dev/COMBAT.md, "An arrow's flight"): prj_base's ModelName (`w_arr_la01a_0` for row 1, the arrow) made at the
//! shot's ProjectileLoad and held at the shooter's Prop01 (0x007E6F70, at (0, 0, ProjectileOffset) in the node, 0 for
//! the bows), detached at ProjectileFire (0x007E80E0), then moved each update and turned along its velocity (0x007E9170),
//! where scripting/attack.rs's `Shot` flies it. At the arrival (0x007E90B0) it is made a child of the object it ends on at that
//! object's aim hook (0x007E79D0), or left where it stopped; it stays prj_base's ImpactTimeout and fades with AlphaFade
//! (render/vfx/projectile.rs's `Landed`, states 3 and 4), then is deleted. Its sounds are creature_sound.rs's (`ProjectileSound`).

use crate::scripting::ScriptObject;
use crate::world::level::{DrawModel, Install, LevelRoot};
use bevy::math::Affine3A;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

/// m2da_base's Projectiles, prj_base.
const PROJECTILES: i32 = 1006;

/// How long an arrow drawn in flight waits for its shot's next frame before it is taken as cut off (the attack cleared
/// under it: Paragon's shot lives in the attack, the engine's projectile on its own); it then lands where it is. One held
/// in the hand goes at its command's end instead ([`remove_projectiles`]).
const CUT_OFF: f32 = 0.5;

/// One frame of an arrow, from the shot that flies it (scripting/attack.rs's `Attacking::carry_out`). `key` tells the shooter's
/// arrows apart (the shot's launch time).
#[derive(Message, Clone, Debug)]
pub struct ArrowSeen {
    pub shooter: u32,
    pub key: u32,
    /// The prj_base row.
    pub row: i32,
    pub phase: ArrowPhase,
}

#[derive(Clone, Copy, Debug)]
pub enum ArrowPhase {
    /// Made and held at the shooter's Prop01 (state 1), each frame until it leaves.
    Held,
    /// In flight at `at` (the game's space), its velocity's way `heading`.
    Flying { at: Vec3, heading: Vec3 },
    /// Arrived at `at`. `target` is the object it ends on (the creature it hit, or an object that stopped it), none for a
    /// wall or a miss's flight; `kept` where it stays where it stopped (its result 5 or 3), else it is put into the
    /// target at its hook.
    Arrived {
        at: Vec3,
        heading: Vec3,
        target: Option<u32>,
        kept: bool,
        /// The target's crust hook it sticks to (+0x4A8, `projectile_manager::start_hook`).
        hook: u32,
    },
}

/// An arrow drawn: whose it is, the time of its last frame, and whether it has arrived (`Landed` then runs it).
#[derive(Component, Debug)]
struct Drawn {
    shooter: u32,
    key: u32,
    row: i32,
    seen: f32,
    flying: bool,
    landed: bool,
    /// The creature or object it is stuck in: made a child of its model at its arrival (the exe's +0x441, +0x4C0 the target).
    stuck_in: Option<u32>,
}

pub struct ArrowsPlugin;

impl Plugin for ArrowsPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<ArrowSeen>().add_systems(
            Update,
            (
                draw_arrows.after(crate::scripting::world_pass::update_creatures),
                unstick_arrows.after(draw_arrows),
                remove_projectiles.after(draw_arrows),
                crate::world::level::draw_models.after(draw_arrows),
                fade_arrows,
                arrow_trails.after(crate::world::level::draw_models),
            ),
        );
    }
}

/// The model turned along `heading`: its +y, the way it points (the arrow's tip, as a spell projectile's way,
/// scripting/abilities.rs). Inferred: the turn 0x007E9170 makes (its roll) is not read; the shortest arc from +y is taken.
fn along(heading: Vec3) -> Quat {
    Quat::from_rotation_arc(Vec3::Y, heading.try_normalize().unwrap_or(Vec3::Y))
}

/// What the launch starts on the model (0x007E80E0): its tree's anim 501, vfxduration, which plays its emitters and lights
/// (render/vfx/start.rs's ModelEffect; a staff's bolt is emitters alone, an arrow has none). Its weapon trail is [`arrow_trails`]'.
fn launched(install: &daolib_sys::Index, row: i32) -> crate::render::vfx::ModelEffect {
    let model = install
        .worksheet_cell(PROJECTILES, row, "ModelName")
        .ok()
        .and_then(|c| c.text().map(|t| t.trim().to_owned()))
        .unwrap_or_default();
    crate::render::vfx::ModelEffect(model)
}

/// The first node of an object's drawing with that name.
fn node_named(entity: Entity, name: &str, children: &Query<&Children>, names: &Query<&Name>) -> Option<Entity> {
    children
        .iter_descendants(entity)
        .find(|e| names.get(*e).is_ok_and(|n| n.as_str().eq_ignore_ascii_case(name)))
}

/// Each arrow's frame: made in the hand, moved in flight, and at its arrival put into what it ends on and left to `Landed`.
#[allow(clippy::too_many_arguments)]
fn draw_arrows(
    mut commands: Commands,
    mut seen: MessageReader<ArrowSeen>,
    time: Res<Time>,
    install: Res<Install>,
    objects: Query<(Entity, &ScriptObject)>,
    mut drawn: Query<(Entity, &mut Drawn, &mut Transform)>,
    (children, names, hooks, globals, roots): (
        Query<&Children>,
        Query<&Name>,
        Query<&crate::creature::model_parts::CrustHook>,
        Query<&GlobalTransform>,
        Query<(Entity, &GlobalTransform), With<LevelRoot>>,
    ),
) {
    let now = time.elapsed_secs();
    let Ok((root, root_at)) = roots.single() else {
        return;
    };
    let to_level = root_at.affine().inverse();
    let events: Vec<ArrowSeen> = seen.read().cloned().collect();
    if !events.is_empty() {
        let entities: HashMap<u32, Entity> = objects.iter().map(|(e, o)| (o.0, e)).collect();
        let mut made: HashMap<(u32, u32), Entity> = HashMap::default();
        for ev in events {
            let found = drawn
                .iter()
                .find(|(_, d, _)| d.shooter == ev.shooter && d.key == ev.key)
                .map(|(e, _, _)| e)
                .or_else(|| made.get(&(ev.shooter, ev.key)).copied());
            let model = || {
                install
                    .0
                    .worksheet_cell(PROJECTILES, ev.row, "ModelName")
                    .ok()
                    .and_then(|c| c.text().map(|t| t.trim().to_owned()))
                    .filter(|t| !t.is_empty())
            };
            let shooter_at = entities
                .get(&ev.shooter)
                .and_then(|e| globals.get(*e).ok())
                .map_or(Vec3::ZERO, |g| to_level.transform_point3(g.translation()));
            match ev.phase {
                ArrowPhase::Held => {
                    if let Some(entity) = found {
                        if let Ok((_, mut d, _)) = drawn.get_mut(entity) {
                            d.seen = now;
                        }
                        continue;
                    }
                    // Held at Prop01 at (0, 0, ProjectileOffset): the bows' offset is 0 (bitm_base rows 19, 20).
                    let (Some(model), Some(hand)) = (
                        model(),
                        entities
                            .get(&ev.shooter)
                            .and_then(|e| node_named(*e, "Prop01", &children, &names)),
                    ) else {
                        continue;
                    };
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
                            Drawn {
                                shooter: ev.shooter,
                                key: ev.key,
                                row: ev.row,
                                seen: now,
                                flying: false,
                                landed: false,
                                stuck_in: None,
                            },
                            Transform::IDENTITY,
                            if hidden {
                                Visibility::Hidden
                            } else {
                                Visibility::default()
                            },
                            DrawModel { model, at: shooter_at },
                            ChildOf(hand),
                        ))
                        .id();
                    made.insert((ev.shooter, ev.key), entity);
                }
                ArrowPhase::Flying { at, heading } | ArrowPhase::Arrived { at, heading, .. } => {
                    let place = Transform::from_translation(at).with_rotation(along(heading));
                    let entity = match found {
                        Some(entity) => {
                            // Detached from the hand at the launch, flying from where it was held (0x007E817A).
                            if let Ok((_, mut d, mut t)) = drawn.get_mut(entity) {
                                d.seen = now;
                                if !d.flying {
                                    d.flying = true;
                                    commands.entity(entity).insert((
                                        ChildOf(root),
                                        Visibility::default(),
                                        launched(&install.0, ev.row),
                                    ));
                                }
                                *t = place;
                            } else {
                                commands.entity(entity).insert((ChildOf(root), place));
                            }
                            entity
                        }
                        None => {
                            let Some(model) = model() else { continue };
                            let entity = commands
                                .spawn((
                                    Name::new(format!("arrow {model}")),
                                    Drawn {
                                        shooter: ev.shooter,
                                        key: ev.key,
                                        row: ev.row,
                                        seen: now,
                                        flying: true,
                                        landed: false,
                                        stuck_in: None,
                                    },
                                    place,
                                    Visibility::default(),
                                    DrawModel { model, at },
                                    launched(&install.0, ev.row),
                                    ChildOf(root),
                                ))
                                .id();
                            made.insert((ev.shooter, ev.key), entity);
                            entity
                        }
                    };
                    let ArrowPhase::Arrived { target, kept, hook, .. } = ev.phase else {
                        continue;
                    };
                    if let Ok((_, mut d, _)) = drawn.get_mut(entity) {
                        d.landed = true;
                    }
                    commands
                        .entity(entity)
                        .insert(crate::render::vfx::Landed::of_row(&install.0, ev.row));
                    // Stuck in the object it ends on: a child of its model at its hook (+0x4A8, picked at its load by
                    // `projectile_manager::start_hook`); a model without that hook gives hook 1, CrustHook1 (0x007E6F4A); none,
                    // and it is not attached: 0x007E7A12.
                    let Some(hook) = target
                        .and_then(|t| entities.get(&t))
                        .and_then(|e| {
                            let of = |id: u32| {
                                children
                                    .iter_descendants(*e)
                                    .find(|n| hooks.get(*n).is_ok_and(|h| u32::from(h.0) == id))
                            };
                            of(hook).or_else(|| of(1))
                        })
                        .and_then(|h| globals.get(h).ok().map(|g| (h, to_level * g.affine())))
                    else {
                        continue;
                    };
                    let (hook, hook_at) = hook;
                    if let Ok((_, mut d, _)) = drawn.get_mut(entity) {
                        d.stuck_in = target;
                    }
                    let rotation = along(heading);
                    // Where the arrow's origin goes, relative to the hook, in the level's space (0x007E7B2E..0x007E7C3B):
                    // one kept where it stopped stays there (its place less the aim point, the hook); one that hit is put
                    // with its impacthook on the hook (its spawnhook's place less its impacthook's). Its turn is kept. A
                    // model without both nodes is put at the hook, turned as the hook (the identity the code starts from).
                    let arrow_at = globals.get(entity).ok().map(|g| g.affine().inverse());
                    let model_place = |name: &str| {
                        let node = node_named(entity, name, &children, &names)?;
                        Some(arrow_at?.transform_point3(globals.get(node).ok()?.translation()))
                    };
                    let world = if kept {
                        Some(Affine3A::from_rotation_translation(rotation, at))
                    } else {
                        match (model_place("spawnhook"), model_place("impacthook")) {
                            (Some(spawn), Some(impact)) => Some(Affine3A::from_rotation_translation(
                                rotation,
                                hook_at.translation.into(),
                            ))
                            .map(|a| a * Affine3A::from_translation(spawn - impact)),
                            _ => None,
                        }
                    };
                    let local = world.map_or(Transform::IDENTITY, |w| {
                        Transform::from_matrix(Mat4::from(hook_at.inverse() * w))
                    });
                    commands.entity(entity).insert((ChildOf(hook), local));
                }
            }
        }
    }
    // A shot cut off under its arrow in flight lands where it is.
    for (entity, mut d, _) in &mut drawn {
        if d.landed || !d.flying || now - d.seen < CUT_OFF {
            continue;
        }
        d.landed = true;
        commands
            .entity(entity)
            .insert(crate::render::vfx::Landed::of_row(&install.0, d.row));
    }
}

/// The arrows a command's end lets go: `Commands::ReleaseLookAtAndProjectiles` (0x00745D70, from `EndShared`) pops the shooter's
/// loaded and unlaunched projectiles and hands each to the manager's slot 0 (0x00745DB0), `RemoveProjectile` (0x00679B90), which
/// destroys it with no impact and no fade. Core files them in `World::removed_projectiles` (shooter, the shot's key); this takes
/// the list and removes each such arrow still in the shooter's hand.
fn remove_projectiles(
    mut commands: Commands,
    mut world: ResMut<crate::scripting::ScriptWorld>,
    arrows: Query<(Entity, &Drawn)>,
) {
    if world.0.removed_projectiles.is_empty() {
        return;
    }
    let removed = std::mem::take(&mut world.0.removed_projectiles);
    for (entity, d) in &arrows {
        if !d.flying && removed.contains(&(d.shooter, d.key)) {
            commands.entity(entity).despawn();
        }
    }
}

/// The arrows stuck in a creature whose appearance changed go at once: `CProjectileManager::RemoveProjectilesStuckInTarget`
/// (0x00679A00, from `CCCreature::SetAppearance` 0x006C15AA) calls the manager's slot 0, `RemoveProjectile` (0x00679B90,
/// vtable 0x00B0D928), on each projectile that is stuck (+0x441) with the creature its target (+0x4C0), which destroys it
/// with no fade. Core files the creature in `World::unstuck` (`projectile_manager::stuck_in`); this takes the list.
fn unstick_arrows(
    mut commands: Commands,
    mut world: ResMut<crate::scripting::ScriptWorld>,
    arrows: Query<(Entity, &Drawn)>,
) {
    if world.0.unstuck.is_empty() {
        return;
    }
    for creature in std::mem::take(&mut world.0.unstuck) {
        for (entity, d) in &arrows {
            if d.stuck_in == Some(creature) {
                commands.entity(entity).despawn();
            }
        }
    }
}

/// An arrow's weapon trails (the arrow's `Cylinder01`; trails.rs): on from its load in the hand (0x007E6F70 calls
/// 0x007E7FC0(1); the launch's call finds them on), off at its arrival (0x007E90B0 step 2, as the arrow has no attached
/// effect) to fade out. Each frame, as the model's nodes are made after the arrow.
fn arrow_trails(
    arrows: Query<(Entity, &Drawn)>,
    children: Query<&Children>,
    mut trails: Query<&mut crate::render::trails::WeaponTrail>,
) {
    for (entity, d) in &arrows {
        crate::render::trails::switch_model(entity, !d.landed, false, &children, &mut trails);
    }
}

/// An arrow's removal fading it (AlphaFade, `Landed::alpha`): over its model's meshes.
fn fade_arrows(
    mut commands: Commands,
    arrows: Query<(Entity, &crate::render::vfx::Landed), With<Drawn>>,
    children: Query<&Children>,
    mut meshes: Query<(
        &mut crate::render::render_path::PathMaterials,
        Option<&crate::scripting::death::Fading>,
    )>,
    mut characters: ResMut<Assets<crate::render::material::DaoCharacter>>,
) {
    for (entity, landed) in &arrows {
        let Some(alpha) = landed.alpha() else { continue };
        for part in children.iter_descendants(entity) {
            if let Ok((mut materials, fading)) = meshes.get_mut(part) {
                crate::scripting::death::fade_part(&mut commands, part, &mut materials, fading, alpha, &mut characters);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arrow(stuck_in: Option<u32>) -> Drawn {
        Drawn {
            shooter: 1,
            key: 0,
            row: 1,
            seen: 0.0,
            flying: true,
            landed: true,
            stuck_in,
        }
    }

    /// `ReleaseLookAtAndProjectiles` (0x00745D70): a command's end destroys the shooter's arrow held in the hand
    /// (`RemoveProjectile` 0x00679B90 at 0x00745DB0), not another shooter's, not another of its own, and not one in flight.
    #[test]
    fn release_look_at_and_projectiles_removes_the_held_arrow_it_names() {
        let held = |shooter: u32, key: u32| Drawn {
            shooter,
            key,
            row: 1,
            seen: 0.0,
            flying: false,
            landed: false,
            stuck_in: None,
        };
        /// Fixture: the shooter whose command ends.
        const SHOOTER: u32 = 1;
        /// Fixture: another creature.
        const OTHER_SHOOTER: u32 = 2;
        /// Fixture: the shot the end lets go.
        const SHOT: u32 = 5;
        /// Fixture: another shot of the same shooter.
        const OTHER_SHOT: u32 = 6;
        let mut app = App::new();
        let mut world = crate::scripting::ScriptWorld(paragon_core::World::default());
        world.0.removed_projectiles.push((SHOOTER, SHOT));
        app.insert_resource(world).add_systems(Update, remove_projectiles);
        let named = app.world_mut().spawn(held(SHOOTER, SHOT)).id();
        let other_key = app.world_mut().spawn(held(SHOOTER, OTHER_SHOT)).id();
        let other_shooter = app.world_mut().spawn(held(OTHER_SHOOTER, SHOT)).id();
        let flying = app
            .world_mut()
            .spawn(Drawn {
                flying: true,
                ..held(SHOOTER, SHOT)
            })
            .id();
        app.update();
        assert!(app.world().get_entity(named).is_err());
        for kept in [other_key, other_shooter, flying] {
            assert!(app.world().get_entity(kept).is_ok());
        }
        assert!(
            app.world()
                .resource::<crate::scripting::ScriptWorld>()
                .0
                .removed_projectiles
                .is_empty()
        );
    }

    #[test]
    fn an_appearance_change_removes_the_arrows_stuck_in_that_creature_only() {
        let mut app = App::new();
        let mut world = crate::scripting::ScriptWorld(paragon_core::World::default());
        world.0.unstuck.push(7);
        app.insert_resource(world).add_systems(Update, unstick_arrows);
        let in_seven = app.world_mut().spawn(arrow(Some(7))).id();
        let in_eight = app.world_mut().spawn(arrow(Some(8))).id();
        let in_wall = app.world_mut().spawn(arrow(None)).id();
        app.update();
        assert!(app.world().get_entity(in_seven).is_err());
        assert!(app.world().get_entity(in_eight).is_ok() && app.world().get_entity(in_wall).is_ok());
        assert!(
            app.world()
                .resource::<crate::scripting::ScriptWorld>()
                .0
                .unstuck
                .is_empty()
        );
    }
}
