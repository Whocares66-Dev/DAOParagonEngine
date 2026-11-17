//! A ranged attack's arrow drawn as the engine's `CProjectile` draws it (DAOLib dev/EFFECTS.md, "5. A projectile at
//! impact"; dev/COMBAT.md, "An arrow's flight"): prj_base's ModelName (`w_arr_la01a_0` for row 1, the arrow) made at the
//! shot's ProjectileLoad and held at the shooter's Prop01 (0x007E6F70, at (0, 0, ProjectileOffset) in the node, the main
//! hand's bitm_base cell, with the ammunition's crust effect placed on it), detached at ProjectileFire (0x007E80E0), then moved each update and turned along its velocity (0x007E9170),
//! where scripting/attack.rs's `Shot` flies it. At the arrival (0x007E90B0) it is made a child of the object it ends on at that
//! object's aim hook (0x007E79D0), or left where it stopped; it stays prj_base's ImpactTimeout and fades with AlphaFade
//! (render/vfx/projectile.rs's `Landed`, states 3 and 4), then is deleted. Its sounds are creature_sound.rs's (`ProjectileSound`).
//!
//! The projectiles of the script world (FireProjectile and FireHomingProjectile, 0x00661C70; a placeable's shot, 0x00751410),
//! which core flies (`paragon_core::game::effects::projectiles::fly_projectiles`), are drawn the same way by [`draw_fired`]: the model at the object's
//! place, turned along its flight, and its crust effect (+0x4AC) placed on it (0x007E6F70).

use crate::scripting::{ScriptObject, ScriptWorld};
use crate::vector::{ToCore, ToGlam};
use crate::world::level::{Install, LevelRoot, ShownArea, drawing::DrawModel};
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;

/// m2da_base's Projectiles, prj_base.
const PROJECTILES: i32 = 1006;

/// How long an arrow drawn in flight waits for its shot's next frame before it is taken as cut off (the attack cleared
/// under it: Paragon's shot lives in the attack, the engine's projectile on its own); it then lands where it is. One held
/// in the hand goes at its command's end instead ([`remove_projectiles`]).
const CUT_OFF: f32 = 0.5;

/// One frame of an arrow, from the shot that flies it (core's `game::swing::carry_out`, its host scripting/attack.rs). `key` tells the shooter's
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
    /// Made and held at the shooter's Prop01 (state 1), each frame until it leaves: at `at` in the node's frame, its crust
    /// effect `crust` (+0x4AC, 0 for none) placed on it (`paragon_core::game::effects::projectiles::attach_to_hold_node`, 0x007E6F70).
    Held { at: Vec3, crust: i32 },
    /// In flight at `at` (the game's space), its velocity's way `heading`.
    Flying { at: Vec3, heading: Vec3 },
    /// Arrived at `at`. `target` is the object it sticks in (the creature it hit, or an object that stopped it), none for a
    /// wall, a miss's flight or a row that does not stay (`paragon_core::game::effects::projectiles::arrive`, 0x007E90FF); `kept` where it stays where
    /// it stopped (its result 5 or 3), else it is put into the target at its hook.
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
    /// Its crust effect has been asked for, the frame after its model is made (as a script projectile's, `Fired`).
    crust_placed: bool,
}

pub struct ArrowsPlugin;

impl Plugin for ArrowsPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<ArrowSeen>().add_systems(
            Update,
            (
                draw_arrows.after(crate::scripting::world_pass::update_creatures),
                draw_fired.after(crate::scripting::world_pass::update_creatures),
                unstick_arrows.after(draw_arrows),
                remove_projectiles.after(draw_arrows),
                crate::world::level::drawing::draw_models
                    .after(draw_arrows)
                    .after(draw_fired),
                fade_arrows,
                stop_attached_effect.after(draw_arrows).after(draw_fired),
                arrow_trails.after(crate::world::level::drawing::draw_models),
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
                ArrowPhase::Held { at, crust } => {
                    if let Some(entity) = found {
                        if let Ok((_, mut d, _)) = drawn.get_mut(entity) {
                            d.seen = now;
                            // Its crust effect placed on it at scale 1 (0x007E7062), once its model's nodes are drawn.
                            if !d.crust_placed {
                                d.crust_placed = true;
                                if crust != 0 {
                                    commands
                                        .entity(entity)
                                        .insert(crate::render::vfx::PlacedEffect(i64::from(crust)));
                                }
                            }
                        }
                        continue;
                    }
                    // Held at Prop01 at (0, 0, ProjectileOffset) in the node's frame (core's `attach_to_hold_node`).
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
                                crust_placed: false,
                            },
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
                                        crust_placed: false,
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
                    // Its place and turn in the hook (`paragon_core::game::effects::projectiles::stick_in_target`, 0x007E79D0). The model's spawnhook and
                    // impacthook as world places where the arrow stands this frame: their places in the arrow's model, turned
                    // and moved by its place (its transform is written this frame, its GlobalTransform not yet). `kept` is the
                    // attack's result 5 or 3: a stop blocks the shot (`block_arrow`), a miss keeps its 3.
                    let rotation = along(heading);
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

/// A projectile of the script world drawn: its object, its prj_base row (+0x4A4) and its crust effect (+0x4AC); whether
/// the crust has been placed, and whether it has landed (`Landed` then runs it).
#[derive(Component, Debug)]
struct Fired {
    id: u32,
    row: i32,
    crust: i32,
    crust_placed: bool,
    landed: bool,
}

/// prj_base's ModelName of a row, none where it names none.
fn model_of(install: &daolib_sys::Index, row: i32) -> Option<String> {
    install
        .worksheet_cell(PROJECTILES, row, "ModelName")
        .ok()
        .and_then(|c| c.text().map(|t| t.trim().to_owned()))
        .filter(|t| !t.is_empty())
}

/// The projectiles of the script world drawn each frame, after core has flown them ([`fired_frame`]).
fn draw_fired(
    mut commands: Commands,
    world: Res<ScriptWorld>,
    install: Res<Install>,
    shown: Res<ShownArea>,
    mut drawn: Query<(Entity, &mut Fired, &mut Transform)>,
    roots: Query<Entity, With<LevelRoot>>,
) {
    let Ok(root) = roots.single() else { return };
    fired_frame(
        &mut commands,
        &world.0,
        shown.0,
        root,
        &mut drawn,
        |row| model_of(&install.0, row),
        |row| crate::render::vfx::Landed::of_row(&install.0, row),
    );
}

/// One frame of the script world's projectiles drawn, `model` and `landed` reading prj_base. Each `CProjectile` drawn in the
/// area shown (core's `drawn_projectile`: flying, in no area or the one shown) gets its model, as `LoadModel` (0x007E7390)
/// loads row +0x4A4's ModelName (the string at +0xC of its cache entry) and the launch (0x007E80E0) plays its anim 501 (the
/// ModelEffect), under the level's root at its object's place (+0x4D0, the source, for a script's: `AttachToHoldNode`
/// 0x007E6F70 sets the position there at 0x007E705D, as it has no owner +0x4BC to hold it). Each frame the drawn model
/// follows its object, turned as the flight turns it ([`paragon_core::game::combat::projectile::Flying::rotation`]). Its crust effect (+0x4AC, not 0)
/// is placed on it, a visual effect row owned by the projectile at scale 1 (`VfxManager::Place` from 0x007E7062, `FLD1` at
/// 0x007E706E): asked the frame after the model is made, once its nodes (and crust hooks) are drawn. Its object landed or
/// gone (the impact destroys it, `land_projectiles`), it stays where it was last seen and `Landed` runs it, as for an arrow.
fn fired_frame(
    commands: &mut Commands,
    world: &paragon_core::world::World,
    shown: Option<u32>,
    root: Entity,
    drawn: &mut Query<(Entity, &mut Fired, &mut Transform)>,
    model: impl Fn(i32) -> Option<String>,
    landed: impl Fn(i32) -> crate::render::vfx::Landed,
) {
    let mut seen: HashSet<u32> = HashSet::default();
    for (entity, mut d, mut place) in drawn.iter_mut() {
        seen.insert(d.id);
        if d.landed {
            continue;
        }
        let object = world.get(d.id);
        if let Some(o) = object {
            place.translation = o.position.glam();
        }
        match object.and_then(|o| o.projectile.as_ref()).filter(|p| !p.landed) {
            Some(p) => {
                if let Some(turn) = p.flying.rotation() {
                    place.rotation = turn.glam();
                }
                if !d.crust_placed {
                    d.crust_placed = true;
                    if d.crust != 0 {
                        commands
                            .entity(entity)
                            .insert(crate::render::vfx::PlacedEffect(i64::from(d.crust)));
                    }
                }
            }
            None => {
                d.landed = true;
                commands.entity(entity).insert(landed(d.row));
            }
        }
    }
    for id in world.ids() {
        if seen.contains(&id) {
            continue;
        }
        let Some(o) = world.get(id) else { continue };
        let Some(p) = paragon_core::game::effects::projectiles::drawn_projectile(o, shown) else {
            continue;
        };
        let Some(model) = model(p.kind) else { continue };
        let at = o.position.glam();
        let turn = p.flying.rotation().map_or(Quat::IDENTITY, ToGlam::glam);
        commands.spawn((
            Name::new(format!("projectile {model}")),
            Fired {
                id,
                row: p.kind,
                crust: p.crust,
                crust_placed: false,
                landed: false,
            },
            Transform::from_translation(at).with_rotation(turn),
            Visibility::default(),
            DrawModel {
                model: model.clone(),
                at,
            },
            crate::render::vfx::ModelEffect(model),
            ChildOf(root),
        ));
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
/// 0x007E7FC0(1); the launch's call finds them on), off at its arrival (0x007E90B0 at 0x007E90C0) to fade out. Each frame,
/// as the model's nodes are made after the arrow.
fn arrow_trails(
    arrows: Query<(Entity, &Drawn)>,
    children: Query<&Children>,
    mut trails: Query<&mut crate::render::trails::WeaponTrail>,
) {
    for (entity, d) in &arrows {
        crate::render::trails::switch_model(entity, !d.landed, false, &children, &mut trails);
    }
}

/// `CProjectile::StopAttachedEffect` (0x007E6860, from `Arrive` 0x007E90B0 at 0x007E90C7): the effect placed on a
/// projectile (+0x480, its crust: `PlacedEffect`) is stopped as it arrives, not at once (`VfxManager::Remove` 0x0079EAE0
/// with 0), so it plays its cessation while the model stays. The model's own effect (`ModelEffect`, held) plays on until
/// the stay is over (`Landed`).
fn stop_attached_effect(
    mut commands: Commands,
    arrived: Query<Entity, (Added<crate::render::vfx::Landed>, Or<(With<Drawn>, With<Fired>)>)>,
    mut effects: Query<(Entity, &mut crate::render::vfx::playing::VisualEffect)>,
) {
    for projectile in &arrived {
        for (entity, mut effect) in &mut effects {
            if effect.owner == projectile && !effect.life.lasts_while_its_owner() && !effect.life.is_stopping() {
                crate::render::vfx::playing::stop(&mut commands, entity, &mut effect);
            }
        }
    }
}

/// An arrow's or a script projectile's removal fading it (AlphaFade, `Landed::alpha`): over its model's meshes.
fn fade_arrows(
    mut commands: Commands,
    arrows: Query<(Entity, &crate::render::vfx::Landed), Or<(With<Drawn>, With<Fired>)>>,
    children: Query<&Children>,
    mut meshes: Query<(
        &mut crate::render::render_path::PathMaterials,
        Option<&crate::scripting::death::Fading>,
    )>,
    mut characters: ResMut<Assets<crate::render::material::character::DaoCharacter>>,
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
            crust_placed: false,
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
            crust_placed: false,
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
        let mut world = crate::scripting::ScriptWorld(paragon_core::world::World::default());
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

    /// Fixture: a prj_base row and the model it names.
    const ROW: i32 = 3;
    const MODEL: &str = "prj_fixture";
    /// Fixture: the crust effect the script asks for.
    const CRUST: i32 = 1043;

    /// `FireProjectile` (193, 0x00661C70) run as a script runs it: from `source` to `point`, with the crust `CRUST`, no wide
    /// angle and no event target; the projectile's id.
    fn fire(world: &mut paragon_core::world::World, source: Vec3, point: Vec3) -> u32 {
        use paragon_core::scripting::{
            machine::{Machine, Op, Script},
            value::Value,
        };
        // The compiler pushes the last argument first, a vector as its three floats, x first.
        let mut ops = vec![
            Op::Const(Value::Object(paragon_core::scripting::value::OBJECT_INVALID)),
            Op::Const(Value::Int(0)),
            Op::Const(Value::Int(CRUST)),
        ];
        for v in [point, source] {
            ops.extend(v.to_array().map(|f| Op::Const(Value::Float(f))));
        }
        ops.push(Op::Const(Value::Int(ROW)));
        ops.extend([
            Op::Action {
                command: paragon_core::scripting::commands::names::FIRE_PROJECTILE,
                args: 6,
            },
            Op::Retn,
        ]);
        let script = std::sync::Arc::new(Script::assemble("fire", ops));
        let mut machine = Machine::default();
        machine
            .run(&script, &mut paragon_core::scripting::commands::Functions::new(world))
            .expect("FireProjectile runs");
        match machine.stack().last() {
            Some(Value::Object(id)) => *id,
            other => panic!("FireProjectile answered {other:?}"),
        }
    }

    fn fired_test_frame(
        mut commands: Commands,
        world: Res<ScriptWorld>,
        mut drawn: Query<(Entity, &mut Fired, &mut Transform)>,
        roots: Query<Entity, With<LevelRoot>>,
    ) {
        let root = roots.single().expect("the level's root");
        fired_frame(
            &mut commands,
            &world.0,
            None,
            root,
            &mut drawn,
            |row| (row == ROW).then(|| MODEL.to_owned()),
            |_| crate::render::vfx::Landed {
                timeout: 0.0,
                alpha_fade: false,
                t: 0.0,
                ceasing: None,
            },
        );
    }

    /// A script's projectile is drawn (issue #50: FireProjectile and FireHomingProjectile made it and landed it, and nothing
    /// drew it): its prj_base model under the level's root at its source (`AttachToHoldNode` 0x007E6F70 with no owner), its
    /// crust effect placed on it once its model is drawn (0x007E7062), and at its landing it is left to `Landed` where it
    /// stopped, drawn once.
    #[test]
    fn a_projectile_a_script_fires_is_drawn_from_its_source_to_its_landing() {
        let mut world = paragon_core::world::World::default();
        let source = Vec3::new(1.0, 2.0, 0.5);
        let point = Vec3::new(6.0, 2.0, 0.5);
        let id = fire(&mut world, source, point);
        let mut app = App::new();
        app.insert_resource(ScriptWorld(world))
            .add_systems(Update, fired_test_frame);
        let root = app.world_mut().spawn((LevelRoot, Transform::IDENTITY)).id();
        let drawn = |app: &mut App| -> Vec<Entity> {
            let mut q = app.world_mut().query_filtered::<Entity, With<Fired>>();
            q.iter(app.world()).collect()
        };
        app.update();
        let fired = drawn(&mut app);
        assert_eq!(fired.len(), 1, "one model drawn for the projectile");
        let e = app.world().entity(fired[0]);
        assert_eq!(e.get::<Fired>().map(|f| (f.id, f.row)), Some((id, ROW)));
        assert_eq!(e.get::<Transform>().map(|t| t.translation), Some(source));
        assert_eq!(e.get::<DrawModel>().map(|m| m.model.as_str()), Some(MODEL));
        assert_eq!(
            e.get::<crate::render::vfx::ModelEffect>().map(|m| m.0.as_str()),
            Some(MODEL)
        );
        assert_eq!(e.get::<ChildOf>().map(ChildOf::parent), Some(root));
        assert!(
            e.get::<crate::render::vfx::PlacedEffect>().is_none(),
            "the crust waits for the model"
        );
        app.update();
        let e = app.world().entity(fired[0]);
        assert_eq!(
            e.get::<crate::render::vfx::PlacedEffect>().map(|p| p.0),
            Some(i64::from(CRUST))
        );
        assert!(e.get::<crate::render::vfx::Landed>().is_none());
        // Core flies it: with no tables at hand it lands on its first update, at its point.
        {
            let mut w = app.world_mut().resource_mut::<ScriptWorld>();
            paragon_core::game::effects::projectiles::fly_projectiles(
                &mut w.0,
                &mut |_, _, _| None,
                &mut |_, _, _, _| Vec::new(),
            );
            let o = w.0.get(id).expect("landed, not yet destroyed");
            assert!(o.projectile.as_ref().is_some_and(|p| p.landed));
        }
        app.update();
        let e = app.world().entity(fired[0]);
        assert_eq!(e.get::<Transform>().map(|t| t.translation), Some(point));
        assert!(e.get::<crate::render::vfx::Landed>().is_some(), "left to Landed");
        // The impact destroys the object; the drawing stays, and no other is made.
        {
            let mut w = app.world_mut().resource_mut::<ScriptWorld>();
            let _ = w.0.next_due();
            assert!(w.0.get(id).is_none(), "destroyed at its landing");
        }
        app.update();
        assert_eq!(drawn(&mut app), fired);
        assert_eq!(
            app.world().entity(fired[0]).get::<Transform>().map(|t| t.translation),
            Some(point)
        );
    }

    /// `Arrive` (0x007E90B0) stops the effect placed on the projectile, not at once (`StopAttachedEffect` 0x007E6860 at
    /// 0x007E90C7: `VfxManager::Remove` with 0), so it goes into its cessation as the projectile arrives; the model's own
    /// effect plays on, as does the crust of an arrow still in flight and an effect on anything else.
    #[test]
    fn arrive_0x007e90b0_stops_the_effect_placed_on_the_projectile_and_not_its_models() {
        use crate::render::vfx::playing::VisualEffect;
        use paragon_core::rendering::visual_effect::clip::PhaseClip;
        use paragon_core::rendering::visual_effect::phases::Phase;
        let clip = || {
            Some(PhaseClip {
                length: 1.0,
                seconds: 1.0,
                channels: Vec::new(),
                events: Vec::new(),
                sampling: Default::default(),
            })
        };
        let phases = || [None, None, clip(), clip()];
        let landed = crate::render::vfx::Landed {
            timeout: 3.0,
            alpha_fade: false,
            t: 0.0,
            ceasing: None,
        };
        let mut app = App::new();
        app.add_systems(Update, stop_attached_effect);
        let arrived = app.world_mut().spawn((arrow(None), landed)).id();
        let flying = app
            .world_mut()
            .spawn(Drawn {
                landed: false,
                ..arrow(None)
            })
            .id();
        let crust = app.world_mut().spawn(VisualEffect::bare(phases(), arrived)).id();
        let model = app
            .world_mut()
            .spawn({
                let mut model = VisualEffect::bare(phases(), arrived);
                model.life = crate::render::vfx::playing::kept_life_of(&model.asset);
                model
            })
            .id();
        let in_flight = app.world_mut().spawn(VisualEffect::bare(phases(), flying)).id();
        app.update();
        let state = |app: &App, e: Entity| {
            let effect = app.world().get::<VisualEffect>(e).expect("the effect");
            (effect.life.phase(), effect.life.is_stopping())
        };
        assert_eq!(state(&app, crust), (Phase::Cessation, true));
        assert_eq!(state(&app, model), (Phase::Duration, false));
        assert_eq!(state(&app, in_flight), (Phase::Duration, false));
    }

    /// `RemoveProjectile` (0x00679B90): an id with no projectile (0x00679BC4 JZ) destroys nothing; the list is still taken.
    #[test]
    fn removing_a_shot_with_no_arrow_destroys_nothing() {
        let mut app = App::new();
        let mut world = crate::scripting::ScriptWorld(paragon_core::world::World::default());
        world.0.removed_projectiles.push((1, 9));
        app.insert_resource(world).add_systems(Update, remove_projectiles);
        let held = app
            .world_mut()
            .spawn(Drawn {
                flying: false,
                landed: false,
                ..arrow(None)
            })
            .id();
        app.update();
        assert!(app.world().get_entity(held).is_ok());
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
        let mut world = crate::scripting::ScriptWorld(paragon_core::world::World::default());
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
