//! A creature's projectile drawn as the engine's `CProjectile` draws it (DAOLib dev/EFFECTS.md, "5. A projectile at
//! impact"; dev/COMBAT.md, "An arrow's flight"): an arrow's prj_base ModelName (`w_arr_la01a_0` for row 1) made at the
//! shot's ProjectileLoad and held at the shooter's Prop01 (0x007E6F70, at (0, 0, ProjectileOffset) in the node, the main
//! hand's bitm_base cell, with the ammunition's crust effect placed on it), detached at ProjectileFire (0x007E80E0), then
//! moved each update and turned along its velocity (0x007E9170); an ability's from its launch. Each is core's world object
//! (`paragon_core::game::effects::projectiles`), read each frame. At the arrival (0x007E90B0, told by the projectile
//! manager's update: abilities.rs's `abilities_frame`) it is made a child of the object it ends on at that object's aim hook
//! (0x007E79D0), or left where it stopped; it stays prj_base's ImpactTimeout and fades with AlphaFade
//! (render/vfx/projectile.rs's `Landed`, states 3 and 4), then is deleted. Its sounds are creature_sound.rs's
//! (`ProjectileSound`).
//!
//! The projectiles no creature owns (FireProjectile and FireHomingProjectile, 0x00661C70; a placeable's shot, 0x00751410)
//! are drawn by [`draw_fired`]: the model at the object's place, turned along its flight, and its crust effect (+0x4AC)
//! placed on it (0x007E6F70).

use crate::scripting::{ObjectDrawings, rules};
use crate::transforms::node_named;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::{Install, LevelRoot, ShownArea, drawing::DrawModel};
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use paragon_core::game::combat::projectile_manager::{ProjectilesCleared, StuckRemoval};
use paragon_data::tables::Tables;

/// m2da_base's Projectiles, prj_base.
const PROJECTILES: i32 = 1006;

/// One frame of a creature's projectile, read from its world object each frame ([`draw_arrows`]) or told at its arrival
/// (`abilities_frame`). `key` is the projectile's object id.
#[derive(Message, Clone, Debug)]
pub struct ArrowSeen {
    pub shooter: u32,
    pub key: u32,
    /// The prj_base row.
    pub row: i32,
    /// Its crust effect (+0x4AC), 0 for none.
    pub crust: i32,
    pub phase: ArrowPhase,
}

#[derive(Clone, Copy, Debug)]
pub enum ArrowPhase {
    /// Made and held at the shooter's Prop01 (state 1), each frame until it leaves: at `at` in the node's frame, its crust
    /// effect placed on it (`paragon_core::game::effects::projectiles::attach_to_hold_node`, 0x007E6F70).
    Held { at: Vec3 },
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

/// An arrow drawn: whose it is, and whether it has arrived (`Landed` then runs it).
#[derive(Component, Debug)]
struct Drawn {
    shooter: u32,
    key: u32,
    row: i32,
    flying: bool,
    landed: bool,
    /// The creature or object it is stuck in: made a child of its model at its arrival (the exe's +0x441, +0x4C0 the target).
    stuck_in: Option<u32>,
    /// Its crust effect (+0x4AC), 0 for none.
    crust: i32,
    /// Its crust effect has been asked for, the frame after its model is made (as a script projectile's, `Fired`).
    crust_placed: bool,
}

pub struct ArrowsPlugin;

impl Plugin for ArrowsPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<ArrowSeen>()
            .add_message::<StuckRemoval>()
            .add_message::<ProjectilesCleared>()
            .add_systems(
                Update,
                (
                    draw_arrows.after(crate::scripting::world_pass::world_frame),
                    fired_projectiles
                        .pipe(draw_fired)
                        .in_set(DrawFiredSet)
                        .after(crate::scripting::world_pass::world_frame),
                    unstick_arrows.after(draw_arrows),
                    clear_drawings.after(draw_arrows).after(DrawFiredSet),
                    remove_projectiles.after(clear_drawings),
                    crate::world::level::drawing::draw_models
                        .after(draw_arrows)
                        .after(DrawFiredSet),
                    fade_arrows,
                    stop_attached_effect.after(draw_arrows).after(DrawFiredSet),
                    arrow_trails.after(crate::world::level::drawing::draw_models),
                ),
            );
    }
}

/// [`draw_fired`] with the projectiles' reading it is piped from: a piped system is named by a set, as a system with an
/// input or an output is no set of its own.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
struct DrawFiredSet;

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

/// Each creature's projectile's frame, as its world object stands: made in the hand, moved in flight, and at its arrival
/// (the messages of the frame) put into what it ends on and left to `Landed`.
fn draw_arrows(
    mut commands: Commands,
    mut seen: MessageReader<ArrowSeen>,
    rules: rules::Rules,
    install: Res<Install>,
    objects: ObjectDrawings,
    mut drawn: Query<(Entity, &mut Drawn)>,
    // The arrows' transforms written, and the target's hook brought up to date (the helper reads every `Transform`): one
    // at a time.
    mut places: ParamSet<(
        Query<&mut Transform, With<Drawn>>,
        bevy::transform::helper::TransformHelper,
    )>,
    (children, names, hooks, globals, roots): (
        Query<&Children>,
        Query<&Name>,
        Query<&crate::creature::model_parts::CrustHook>,
        Query<&GlobalTransform>,
        Query<(Entity, &GlobalTransform), With<LevelRoot>>,
    ),
) {
    let Ok((root, root_at)) = roots.single() else {
        return;
    };
    let to_level = root_at.affine().inverse();
    let mut events = creatures_projectiles(&rules);
    events.extend(seen.read().cloned());
    if !events.is_empty() {
        let mut made: HashMap<(u32, u32), Entity> = HashMap::default();
        for ev in events {
            let found = drawn
                .iter()
                .find(|(_, d)| d.shooter == ev.shooter && d.key == ev.key)
                .map(|(e, _)| e)
                .or_else(|| made.get(&(ev.shooter, ev.key)).copied());
            let model = || {
                install
                    .0
                    .worksheet_cell(PROJECTILES, ev.row, "ModelName")
                    .ok()
                    .and_then(|c| c.text().map(|t| t.trim().to_owned()))
                    .filter(|t| !t.is_empty())
            };
            let shooter_at = objects
                .entity(ev.shooter)
                .and_then(|e| globals.get(e).ok())
                .map_or(Vec3::ZERO, |g| to_level.transform_point3(g.translation()));
            match ev.phase {
                ArrowPhase::Held { at } => {
                    let crust = ev.crust;
                    if let Some(entity) = found {
                        if let Ok((_, mut d)) = drawn.get_mut(entity) {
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
                        objects
                            .entity(ev.shooter)
                            .and_then(|e| node_named(e, "Prop01", &children, &names)),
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
                                flying: false,
                                landed: false,
                                stuck_in: None,
                                crust: ev.crust,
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
                            if let Ok((_, mut d)) = drawn.get_mut(entity) {
                                if !d.flying {
                                    d.flying = true;
                                    commands.entity(entity).insert((
                                        ChildOf(root),
                                        Visibility::default(),
                                        launched(&install.0, ev.row),
                                    ));
                                }
                                if let Ok(mut t) = places.p0().get_mut(entity) {
                                    *t = place;
                                }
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
                                        flying: true,
                                        landed: false,
                                        stuck_in: None,
                                        crust: ev.crust,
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
                    if let Ok((_, mut d)) = drawn.get_mut(entity) {
                        d.landed = true;
                    }
                    commands
                        .entity(entity)
                        .insert(crate::render::vfx::Landed::of_row(&install.0, ev.row));
                    // Stuck in the object it ends on: a child of its model at its hook (+0x4A8, picked at its load by
                    // `projectile_manager::start_hook`); a model without that hook gives hook 1, CrustHook1 (0x007E6F4A); none,
                    // and it is not attached: 0x007E7A12. The hook's world place and turn are brought up to date before they are
                    // read (`StickInTarget` 0x007E79D0 calls `UpdateAndGetWorldRotation` 0x0055DB10, and the attachment's update
                    // `EnsureTransformsUpdated` on the node it hangs from): a target drawn or moved this frame gives its hook
                    // where it stands ([`crate::transforms::world_transform`]).
                    let Some(hook) = target
                        .and_then(|t| objects.entity(t))
                        .and_then(|e| {
                            let of = |id: u32| {
                                children
                                    .iter_descendants(e)
                                    .find(|n| hooks.get(*n).is_ok_and(|h| u32::from(h.0) == id))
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
}

/// The frame of each projectile a creature owns, as its world object stands: held at its owner's hand, or in flight.
fn creatures_projectiles(rules: &rules::Rules) -> Vec<ArrowSeen> {
    use paragon_core::game::effects::projectiles::{Phase, attach_to_hold_node};
    let mut frames = Vec::new();
    for id in rules.ids() {
        let (Some(p), Some(place)) = (rules.projectile(id), rules.place(id)) else {
            continue;
        };
        if !rules
            .get(p.owner)
            .is_some_and(|w| w.kind == paragon_core::world::state::object::ObjectType::Creature)
        {
            continue;
        }
        let phase = match p.phase {
            Phase::Held => ArrowPhase::Held {
                at: attach_to_hold_node(p.offset).glam(),
            },
            Phase::Flying => ArrowPhase::Flying {
                at: place.position.glam(),
                heading: Some(p.flying.heading().glam())
                    .filter(|h| *h != Vec3::ZERO)
                    .unwrap_or(Vec3::Y),
            },
            Phase::Removed => continue,
        };
        frames.push(ArrowSeen {
            shooter: p.owner,
            key: id,
            row: p.kind,
            crust: p.crust,
            phase,
        });
    }
    frames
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

/// The projectiles of the script world as the rules hold them this frame, read for [`draw_fired`] ([`fired_seen`]).
fn fired_projectiles(world: &World, shown: Res<ShownArea>, drawn: Query<&Fired>) -> FiredSeen {
    fired_seen(rules::rules(world), drawn, shown.0)
}

/// The projectiles of the script world drawn each frame, after core has flown them ([`fired_frame`]).
fn draw_fired(
    In(seen): In<FiredSeen>,
    mut commands: Commands,
    install: Res<Install>,
    mut drawn: Query<(Entity, &mut Fired, &mut Transform)>,
    roots: Query<Entity, With<LevelRoot>>,
) {
    let Ok(root) = roots.single() else { return };
    fired_frame(
        &mut commands,
        seen,
        root,
        &mut drawn,
        |row| model_of(&install.0, row),
        |row| crate::render::vfx::Landed::of_row(&install.0, row),
    );
}

/// A drawn projectile's object as the rules hold it: its place where it stands, and while its projectile flies, the
/// flight's turn (none where the flight gives none).
struct FiredObject {
    at: Option<Vec3>,
    flying: Option<Option<Quat>>,
}

/// A projectile of the area shown that has no drawing yet: its object, its prj_base row (+0x4A4), its crust effect (+0x4AC),
/// its place and its turn.
struct NewFired {
    id: u32,
    row: i32,
    crust: i32,
    at: Vec3,
    turn: Quat,
}

/// What [`fired_frame`] reads of the rules in a frame: each drawn projectile still flying by its object's id, and the
/// projectiles to draw, in ascending id.
#[derive(Default)]
struct FiredSeen {
    drawn: HashMap<u32, FiredObject>,
    new: Vec<NewFired>,
}

/// [`FiredSeen`] read from the rules' world: of each drawn projectile not landed, its object; then each projectile core's
/// `drawn_projectile` draws in the area `shown` (flying, in no area or the one shown) that has no drawing.
fn fired_seen<'a>(
    world: &paragon_core::world::World,
    drawn: impl IntoIterator<Item = &'a Fired>,
    shown: Option<u32>,
) -> FiredSeen {
    let mut seen = FiredSeen::default();
    let mut ids: HashSet<u32> = HashSet::default();
    for d in drawn {
        ids.insert(d.id);
        if d.landed {
            continue;
        }
        let flying = world
            .projectile(d.id)
            .filter(|p| p.in_flight())
            .map(|p| p.flying.rotation().map(ToGlam::glam));
        seen.drawn.insert(
            d.id,
            FiredObject {
                at: world.place(d.id).map(|o| o.position.glam()),
                flying,
            },
        );
    }
    for id in world.ids() {
        if ids.contains(&id) {
            continue;
        }
        let (Some(_), Some(place)) = (world.get(id), world.place(id)) else {
            continue;
        };
        let Some(p) = paragon_core::game::effects::projectiles::drawn_projectile(world, id, shown) else {
            continue;
        };
        seen.new.push(NewFired {
            id,
            row: p.kind,
            crust: p.crust,
            at: place.position.glam(),
            turn: p.flying.rotation().map_or(Quat::IDENTITY, ToGlam::glam),
        });
    }
    seen
}

/// One frame of the script world's projectiles drawn from what [`fired_seen`] read, `model` and `landed` reading prj_base.
/// Each `CProjectile` drawn in the area shown (core's `drawn_projectile`: flying, in no area or the one shown) gets its model,
/// as `LoadModel` (0x007E7390) loads row +0x4A4's ModelName (the string at +0xC of its cache entry) and the launch
/// (0x007E80E0) plays its anim 501 (the ModelEffect), under the level's root at its object's place (+0x4D0, the source, for a
/// script's: `AttachToHoldNode` 0x007E6F70 sets the position there at 0x007E705D, as it has no owner +0x4BC to hold it). Each
/// frame the drawn model follows its object, turned as the flight turns it
/// ([`paragon_core::game::combat::projectile::Flying::rotation`]). Its crust effect (+0x4AC, not 0) is placed on it, a visual
/// effect row owned by the projectile at scale 1 (`VfxManager::Place` from 0x007E7062, `FLD1` at 0x007E706E): asked the frame
/// after the model is made, once its nodes (and crust hooks) are drawn. Its object landed or gone (the impact destroys it,
/// `land_projectiles`), it stays where it was last seen and `Landed` runs it, as for an arrow.
fn fired_frame(
    commands: &mut Commands,
    seen: FiredSeen,
    root: Entity,
    drawn: &mut Query<(Entity, &mut Fired, &mut Transform)>,
    model: impl Fn(i32) -> Option<String>,
    landed: impl Fn(i32) -> crate::render::vfx::Landed,
) {
    for (entity, mut d, mut place) in drawn.iter_mut() {
        if d.landed {
            continue;
        }
        let Some(object) = seen.drawn.get(&d.id) else {
            continue;
        };
        if let Some(at) = object.at {
            place.translation = at;
        }
        match object.flying {
            Some(turn) => {
                if let Some(turn) = turn {
                    place.rotation = turn;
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
    for p in seen.new {
        let Some(model) = model(p.row) else { continue };
        commands.spawn((
            Name::new(format!("projectile {model}")),
            Fired {
                id: p.id,
                row: p.row,
                crust: p.crust,
                crust_placed: false,
                landed: false,
            },
            Transform::from_translation(p.at).with_rotation(p.turn),
            Visibility::default(),
            DrawModel {
                model: model.clone(),
                at: p.at,
            },
            crate::render::vfx::ModelEffect(model),
            ChildOf(root),
        ));
    }
}

/// What becomes of an arrow's drawing whose world object went with no arrival drawn: one still in the hand was let go by its
/// command's end (`Commands::ReleaseLookAtAndProjectiles` 0x00745D70 hands it to `RemoveProjectile` 0x00679B90, which
/// destroys it with no impact and no fade) and goes; one in flight lands where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gone {
    Released,
    CutOff,
}

/// [`Gone`] for an arrow drawn, its world object's projectile part `projectile` (none where its object went), none
/// while its object stands or once it has arrived.
fn gone(projectile: Option<&paragon_core::game::effects::projectiles::Projectile>, d: &Drawn) -> Option<Gone> {
    if d.landed || projectile.is_some() {
        return None;
    }
    Some(if d.flying { Gone::CutOff } else { Gone::Released })
}

/// The arrows whose world object went with no arrival drawn ([`Gone`]).
fn remove_projectiles(
    mut commands: Commands,
    rules: rules::Rules,
    install: Res<Install>,
    arrows: Query<(Entity, &Drawn), Without<crate::render::vfx::Landed>>,
) {
    for (entity, d) in &arrows {
        match gone(rules.projectile(d.key), d) {
            Some(Gone::CutOff) => {
                commands
                    .entity(entity)
                    .insert(crate::render::vfx::Landed::of_row(&install.0, d.row));
            }
            Some(Gone::Released) => commands.entity(entity).despawn(),
            None => {}
        }
    }
}

/// The arrows stuck in a creature whose appearance changed go at once: `CProjectileManager::RemoveProjectilesStuckInTarget`
/// (0x00679A00, from `CCCreature::SetAppearance` 0x006C15AA) calls the manager's slot 0, `RemoveProjectile` (0x00679B90,
/// vtable 0x00B0D928), on each projectile that is stuck (+0x441) with the creature its target (+0x4C0), which destroys it
/// with no fade. Core tells the creature as a [`StuckRemoval`] at the change; a creature told twice is one removal, its
/// arrows gone at the first.
fn unstick_arrows(mut commands: Commands, mut removals: MessageReader<StuckRemoval>, arrows: Query<(Entity, &Drawn)>) {
    if removals.is_empty() {
        return;
    }
    let targets: HashSet<u32> = removals.read().map(|r| r.target).collect();
    for (entity, d) in &arrows {
        if d.stuck_in.is_some_and(|target| targets.contains(&target)) {
            commands.entity(entity).despawn();
        }
    }
}

/// Every projectile's drawing gone at once, with no fade, as core clears the projectiles (`RemoveAllProjectiles` 0x006799A0,
/// [`ProjectilesCleared`]): each id goes to `RemoveProjectile` (0x00679B90), which deletes it whatever its state, so an arrow
/// stuck in its target or fading (states 3 and 4) goes with one held or in flight.
fn clear_drawings(
    mut commands: Commands,
    mut cleared: MessageReader<ProjectilesCleared>,
    drawn: Query<Entity, Or<(With<Drawn>, With<Fired>)>>,
) {
    if cleared.read().count() == 0 {
        return;
    }
    for entity in &drawn {
        commands.entity(entity).try_despawn();
    }
}

/// An arrow's weapon trails (the arrow's `Cylinder01`; trails.rs), as core's `weapon_trails_on` says: off in the hand, on
/// in flight, off at the arrival to fade out, and never with a crust effect. Each frame, as the model's nodes are made after
/// the arrow.
fn arrow_trails(
    arrows: Query<(Entity, &Drawn)>,
    children: Query<&Children>,
    mut trails: Query<&mut crate::render::trails::WeaponTrail>,
) {
    for (entity, d) in &arrows {
        let on = paragon_core::game::effects::projectiles::weapon_trails_on(d.flying, d.landed, d.crust);
        crate::render::trails::switch_model(entity, on, false, &children, &mut trails);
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
            flying: true,
            landed: true,
            stuck_in,
            crust: 0,
            crust_placed: false,
        }
    }

    /// `ReleaseLookAtAndProjectiles` (0x00745D70): a command's end destroys the shooter's arrow held in the hand
    /// (`RemoveProjectile` 0x00679B90 at 0x00745DB0), and its drawing goes with it; an arrow whose object stands is kept,
    /// and one in flight whose object went with no arrival lands where it is.
    #[test]
    fn an_arrow_whose_object_went_is_let_go_from_the_hand_and_lands_in_flight() {
        let held = |key: u32| Drawn {
            shooter: 1,
            key,
            row: 1,
            flying: false,
            landed: false,
            stuck_in: None,
            crust: 0,
            crust_placed: false,
        };
        let mut world = paragon_core::world::World::default();
        let standing = world.add(
            paragon_core::world::state::object::ObjectType::Projectile,
            "",
            "",
            paragon_core::scripting::value::OBJECT_INVALID,
            paragon_core::math::Vec3::ZERO,
        );
        world.insert_part(
            standing,
            paragon_core::game::effects::projectiles::Projectile::default(),
        );
        /// Fixture: an object id the world does not hold.
        const GONE: u32 = 4_000;
        assert_eq!(gone(world.projectile(GONE), &held(GONE)), Some(Gone::Released));
        assert_eq!(gone(world.projectile(standing), &held(standing)), None);
        let flying = Drawn {
            flying: true,
            ..held(GONE)
        };
        assert_eq!(gone(world.projectile(GONE), &flying), Some(Gone::CutOff));
        let arrived = Drawn {
            landed: true,
            ..held(GONE)
        };
        assert_eq!(gone(world.projectile(GONE), &arrived), None);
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
            .run(&script, &mut paragon_core::scripting::delivery::functions(world))
            .expect("FireProjectile runs");
        match machine.stack().last() {
            Some(Value::Object(id)) => *id,
            other => panic!("FireProjectile answered {other:?}"),
        }
    }

    fn fired_test_seen(world: &World, drawn: Query<&Fired>) -> FiredSeen {
        fired_seen(rules::rules(world), drawn, None)
    }

    fn fired_test_frame(
        In(seen): In<FiredSeen>,
        mut commands: Commands,
        mut drawn: Query<(Entity, &mut Fired, &mut Transform)>,
        roots: Query<Entity, With<LevelRoot>>,
    ) {
        let root = roots.single().expect("the level's root");
        fired_frame(
            &mut commands,
            seen,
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
        rules::rules_into(app.world_mut(), world);
        app.add_systems(Update, fired_test_seen.pipe(fired_test_frame));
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
        // Core flies it: with no tables at hand it arrives on its first update, at its point, and its object goes.
        {
            let w = rules::rules_mut(app.world_mut());
            paragon_core::game::effects::projectiles::update_projectile(
                &mut paragon_core::scripting::delivery::functions(w).game,
                &mut paragon_core::game::effects::projectiles::NoLevel,
                id,
            );
            assert!(w.get(id).is_none(), "gone at its arrival");
        }
        app.update();
        // The drawing stays where it was last seen, left to Landed, and no other is made.
        let e = app.world().entity(fired[0]);
        assert!(e.get::<crate::render::vfx::Landed>().is_some(), "left to Landed");
        app.update();
        assert_eq!(drawn(&mut app), fired);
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

    #[test]
    fn an_appearance_change_removes_the_arrows_stuck_in_that_creature_only() {
        let mut app = App::new();
        let mut world = paragon_core::world::World::default();
        world.tell(StuckRemoval { target: 7 });
        rules::rules_into(app.world_mut(), world);
        app.add_message::<StuckRemoval>().add_systems(Update, unstick_arrows);
        let in_seven = app.world_mut().spawn(arrow(Some(7))).id();
        let in_eight = app.world_mut().spawn(arrow(Some(8))).id();
        let in_wall = app.world_mut().spawn(arrow(None)).id();
        app.update();
        assert!(app.world().get_entity(in_seven).is_err());
        assert!(app.world().get_entity(in_eight).is_ok() && app.world().get_entity(in_wall).is_ok());
        // The removal is taken once: an arrow stuck in the same creature later stays.
        let later_in_seven = app.world_mut().spawn(arrow(Some(7))).id();
        app.update();
        assert!(app.world().get_entity(later_in_seven).is_ok());
    }
}
