//! The party picker's stage (#243, #152): the 3D scene behind partypicker.gfx, where the game shows one figure for each
//! entry of the picker's pool and picks a follower by a ray through the stage's camera. DAOLib 403427d, dev/PARTY.md "The
//! 3D stage" (lib-agent-2's reading of the GOG exe):
//!
//! - The engine switches the renderer's active scene to the module's SharedCharacterStage (`char_stage`, 0x00707040) and
//!   makes one fresh creature for each entry (0x007662A0), copying the follower's appearance and equipment, in that scene
//!   only. Each stands on the stage mark tagged `char_` + its tag (0x0076AE90: otherwise the next mark of its Stature's
//!   list, `char_short`, `char_med`, `char_tall`; otherwise the origin). Nothing is scaled.
//! - The camera (0x007672C0): field of view 30 degrees, at `P + d F + (-0.5) (F.y, -F.x, 0) + (0, 0, 2.5)` from the hero's
//!   clone (position P, facing F), d 7.75 (7.0 from an aspect of 1.6), looking at `P + (0, 0, 0.75)`. PanCameraLeft and
//!   PanCameraRight (0x00765990, 0x007659E0) slide it 1 m along its right over 1 s.
//! - The pick (0x007675B0): the mouse through that camera, matched to the clones.
//! - Leave (0x0076BEC0) destroys the clones and restores the camera.
//!
//! What is done here, as the first working pass: the camp stays the one area the app has (the area's resources are
//! global), so the stage is a place 3 km from it in the same world, under the level's root, seen by the one camera while the
//! picker is up (the sky follows the camera). The clones are copies of the followers' figures (as the portraits' studio
//! copies a figure, gui_portrait.rs), standing as they stood, not the engine's fresh creatures with their blend trees; the
//! poses (673 to 676), the sounds, the crust effects and the unavailable tint are not made yet. The stage's own set is
//! drawn: char_stage's layout (oth999d: floor, three arches, the platform glow), its lamps and lightmaps, by
//! level::spawn_stage_set, and its three figure lights light the clones (DAOLib dev/CHARGEN.md, "The stage the camera
//! looks at").
//!
//! Found while making it: a clone's skins name the source's bones (the entity mapping of the copy did not reach
//! `SkinnedMesh::joints`), so the bodies were drawn in the camp and only the weapons (on the clone's own bones) at the
//! stage; `reveal` puts each joint on the clone's bone at the same place in the tree.
//!
//! Inferred: the pan's sign (left is minus the camera's right) and its curve (linear; the engine's "curve 3" was not read).

use crate::gui::SharedTree;
use crate::level::{Install, LevelRoot};
use crate::render_path::PathCamera;
use crate::scripting::{ScriptObject, ScriptWorld};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

/// Where the stage is in the game's frame, from the camp (the camp's areas are a few hundred metres across).
const OFFSET: Vec3 = Vec3::new(3000.0, 0.0, 0.0);
/// The camera's field of view (0x00C0D710), in degrees.
const FOV: f32 = 30.0;
/// The distance in front of the hero (0x00C0D704, and 0x00C0D708 from an aspect of 1.6).
const DISTANCE: f32 = 7.75;
const DISTANCE_WIDE: f32 = 7.0;
const WIDE: f32 = 1.6;
/// The pan's length and time.
const PAN: f32 = 1.0;
const PAN_SECONDS: f32 = 1.0;

/// A figure of the stage: the pool entry's creature.
#[derive(Component)]
pub(crate) struct PickerClone(pub u32);

/// The stage's state while the picker is up.
#[derive(Resource, Default)]
pub(crate) struct PickerStage {
    /// The stage's clones are made.
    made: bool,
    /// The camera and field of view found, given back at the leave.
    saved: Option<(Transform, f32)>,
    /// The hero's clone: position and facing (the game's frame).
    hero: Option<(Vec3, Vec3)>,
    /// The pan: along the camera's right, now and wanted; seconds since it began.
    pan: f32,
    pan_from: f32,
    pan_to: f32,
    pan_t: f32,
    /// The level root the stage's set was asked for under (the set is a child of it and goes with it).
    set_for: Option<Entity>,
}

pub(crate) struct PickerStagePlugin;

impl Plugin for PickerStagePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PickerStage>()
            .add_systems(Update, (clones, reveal, lighting).chain())
            .add_systems(
                PostUpdate,
                camera
                    .after(crate::camera::place)
                    .after(crate::camera::dialogue_view)
                    .before(TransformSystems::Propagate),
            );
    }
}

/// The partypicker row of a creature's tag: its Stature (default 1, 0x00767830).
fn stature(install: &daolib_sys::Index, tag: &str) -> i64 {
    (0..64)
        .map_while(|row| {
            let cell = |c: &str| install.worksheet_cell(158, row, c).ok();
            Some((
                cell("Tag")?.text().map(str::to_owned)?,
                cell("Stature").and_then(|c| c.number()),
            ))
        })
        .find(|(t, _)| t.eq_ignore_ascii_case(tag))
        .and_then(|(_, s)| s)
        .map_or(1, |s| s as i64)
}

/// The clones made when the picker opens (the pool's creatures: the hero, the chosen, the offered) and destroyed when it
/// closes (Leave, 0x0076BEC0).
#[allow(clippy::too_many_arguments)]
fn clones(
    tree: Res<SharedTree>,
    world: Res<ScriptWorld>,
    install: Res<Install>,
    mut stage: ResMut<PickerStage>,
    root: Query<Entity, With<LevelRoot>>,
    sources: Query<(Entity, &ScriptObject, &Transform), (Without<PickerClone>, With<Children>)>,
    existing: Query<Entity, With<PickerClone>>,
    mut commands: Commands,
) {
    let up = tree.0.lock().unwrap().picker.is_some();
    if !up {
        if stage.made {
            for e in &existing {
                commands.entity(e).despawn();
            }
            stage.made = false;
            stage.hero = None;
            stage.pan = 0.0;
            stage.pan_from = 0.0;
            stage.pan_to = 0.0;
            stage.pan_t = PAN_SECONDS;
        }
        return;
    }
    if stage.made {
        return;
    }
    let Ok(root) = root.single() else {
        return;
    };
    // The stage's own set, the area's level (char_stage's Layout, oth999d): its rooms, models and lamps, drawn once under
    // the root and kept (the engine never unloads the stage).
    if stage.set_for != Some(root) {
        stage.set_for = Some(root);
        let layout = crate::area::Area::read(&install.0, "char_stage")
            .map(|a| a.layout)
            .unwrap_or_else(|_| "oth999d".to_owned());
        commands.run_system_cached_with(crate::level::spawn_stage_set, (root, layout, OFFSET));
    }
    // The pool's every creature, the hero first: the build (0x0076C170) makes a clone for each of party+0x244's creatures
    // (skipping only one whose +0x610 byte is set) and marks the hero's entry (+0x10); the camera (0x007672C0) is placed from
    // that entry's clone, and the stage has a `char_player` mark for it. So the hero stands on the stage with the followers.
    let ids: Vec<u32> = {
        let t = tree.0.lock().unwrap();
        let picker = t.picker.as_ref().unwrap();
        let mut ids = vec![world.0.hero()];
        let offered = paragon_script::screens::picker_offered(&world.0, &picker.order);
        for o in picker.chosen.iter().copied().chain(offered) {
            if !ids.contains(&o) {
                ids.push(o);
            }
        }
        ids
    };
    stage.made = true;
    let area = crate::area::Area::read(&install.0, "char_stage").ok();
    let marks: Vec<&crate::area::Placed> = area.iter().flat_map(|a| a.waypoints.iter()).collect();
    let mut used: Vec<usize> = Vec::new();
    for id in ids {
        let Some(object) = world.0.get(id) else { continue };
        let tag = object.tag.to_ascii_lowercase();
        let named = format!("char_{tag}");
        let by_name = marks.iter().position(|m| m.tag.eq_ignore_ascii_case(&named));
        let prefix = match stature(&install.0, &tag) {
            0 => "char_short",
            2 => "char_tall",
            _ => "char_med",
        };
        let mark = by_name.or_else(|| {
            marks
                .iter()
                .enumerate()
                .position(|(i, m)| !used.contains(&i) && m.tag.to_ascii_lowercase().starts_with(prefix))
        });
        let (at, yaw) = match mark {
            Some(i) => {
                used.push(i);
                (marks[i].at, marks[i].turn.to_euler(EulerRot::ZYX).0)
            }
            None => (Vec3::ZERO, 0.0),
        };
        if id == world.0.hero() {
            stage.hero = Some((at, (Quat::from_rotation_z(yaw) * Vec3::Y).normalize()));
        }
        let Some((source, _, local)) = sources.iter().find(|(_, o, _)| o.0 == id) else {
            info!("party picker: stage: no figure for {tag} ({id})");
            continue;
        };
        let clone = commands
            .entity(source)
            .clone_and_spawn_with_opt_in(|b| {
                b.linked_cloning(true).allow::<(
                    Transform,
                    Visibility,
                    Name,
                    Mesh3d,
                    bevy::mesh::skinning::SkinnedMesh,
                    bevy::camera::visibility::DynamicSkinnedMeshBounds,
                    MeshMaterial3d<crate::material::DaoStatic>,
                    MeshMaterial3d<crate::material::DaoCharacter>,
                    MeshMaterial3d<StandardMaterial>,
                    ChildOf,
                    Children,
                )>();
            })
            .id();
        commands.entity(clone).insert((
            Transform {
                translation: at + OFFSET,
                rotation: Quat::from_rotation_z(yaw),
                scale: local.scale,
            },
            Visibility::Inherited,
            PickerClone(id),
            CloneOf(source),
            ChildOf(root),
        ));
        info!(
            "party picker: stage: {tag} ({id}) at {at:?}, yaw {:.0}",
            yaw.to_degrees()
        );
    }
}

/// The copies shown: whatever the source's parts were hidden for (the area's own visibility passes over its figures) is
/// not the clone's. Once, when the copy has its meshes.
#[derive(Component)]
struct Revealed;

/// The figure a clone was copied from, to put the clone's skins on the clone's own bones.
#[derive(Component)]
struct CloneOf(Entity);

fn reveal(
    figures: Query<(Entity, &CloneOf), (With<PickerClone>, Without<Revealed>)>,
    children: Query<&Children>,
    mut skins: Query<&mut bevy::mesh::skinning::SkinnedMesh>,
    meshes: Query<(), With<Mesh3d>>,
    mut seen: Query<&mut Visibility>,
    mut materials: Query<&mut MeshMaterial3d<crate::material::DaoCharacter>>,
    mut characters: ResMut<Assets<crate::material::DaoCharacter>>,
    mut commands: Commands,
) {
    for (figure, source) in &figures {
        let parts: Vec<Entity> = children.iter_descendants(figure).collect();
        // The copy's skins name the source's bones (the clone's entity mapping did not reach them): each joint is put on
        // the clone's bone at the same place in the tree.
        let from: Vec<Entity> = std::iter::once(source.0)
            .chain(children.iter_descendants(source.0))
            .collect();
        let to: Vec<Entity> = std::iter::once(figure).chain(parts.iter().copied()).collect();
        let map: std::collections::HashMap<Entity, Entity> = from.into_iter().zip(to).collect();
        if !parts.iter().any(|p| meshes.contains(*p)) {
            continue;
        }
        for part in parts {
            if let Ok(mut skin) = skins.get_mut(part) {
                for joint in &mut skin.joints {
                    if let Some(own) = map.get(joint) {
                        *joint = *own;
                    }
                }
            }
            if let Ok(mut v) = seen.get_mut(part) {
                *v = Visibility::Inherited;
            }
            // Each its own material: the area's lights are positions in its own place, and the stage is a place of its own.
            if let Ok(mut handle) = materials.get_mut(part)
                && let Some(material) = characters.get(&handle.0).cloned()
            {
                handle.0 = characters.add(material);
            }
        }
        commands.entity(figure).insert(Revealed);
    }
}

/// The stage's lights on the figures' character materials: the three figure lights of the stage level's `_lc` layout
/// (oth999d_0_lc, affect domain 1: char_001 to char_003) and its layout's ambient, as the engine's light list gives a
/// figure in that area. The rest (no sun in a room level; the probe near black) is as `gui_portrait::light` leaves it.
fn lighting(
    sets: Query<&crate::level::StageSet>,
    figures: Query<Entity, With<PickerClone>>,
    children: Query<&Children>,
    materials: Query<&MeshMaterial3d<crate::material::DaoCharacter>>,
    mut characters: ResMut<Assets<crate::material::DaoCharacter>>,
) {
    let Ok(set) = sets.single() else { return };
    let mut lights = [(Vec3::ZERO, 0.0, Vec3::ZERO); 3];
    for (slot, light) in lights.iter_mut().zip(&set.fills) {
        *slot = *light;
    }
    for figure in &figures {
        for part in children.iter_descendants(figure) {
            if let Ok(handle) = materials.get(part)
                && let Some(mut material) = characters.get_mut(&handle.0)
            {
                crate::gui_portrait::light(&mut material.params, &lights);
                material.params.ambient = set.ambient.extend(material.params.ambient.w);
            }
        }
    }
}

/// The camera over the stage while the picker is up, given back at its leave.
fn camera(
    time: Res<Time<Real>>,
    mut stage: ResMut<PickerStage>,
    tree: Res<SharedTree>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut cameras: Query<(&mut Transform, &mut Projection), With<PathCamera>>,
) {
    let up = tree.0.lock().unwrap().picker.is_some();
    if !up {
        if let Some((at, fov)) = stage.saved.take() {
            for (mut camera, mut projection) in &mut cameras {
                *camera = at;
                if let Projection::Perspective(p) = projection.as_mut() {
                    p.fov = fov;
                }
            }
        }
        return;
    }
    let Some((p, f)) = stage.hero.filter(|_| stage.made) else {
        return;
    };
    if stage.saved.is_none()
        && let Some((camera, projection)) = cameras.iter().next()
        && let Projection::Perspective(persp) = projection
    {
        stage.saved = Some((*camera, persp.fov));
    }
    // PanCameraLeft and PanCameraRight, the movie's messages, queued by gui_party.rs.
    let pans: Vec<f32> = std::mem::take(&mut tree.0.lock().unwrap().picker.as_mut().unwrap().pans);
    for by in pans {
        stage.pan_from = stage.pan;
        stage.pan_to += by * PAN;
        stage.pan_t = 0.0;
    }
    // The pan, linear over a second.
    if stage.pan_t < PAN_SECONDS {
        stage.pan_t = (stage.pan_t + time.delta_secs()).min(PAN_SECONDS);
        let k = stage.pan_t / PAN_SECONDS;
        stage.pan = stage.pan_from + (stage.pan_to - stage.pan_from) * k;
    }
    let aspect = window.single().map_or(1.6, |w| w.width() / w.height().max(1.0));
    let d = if aspect >= WIDE { DISTANCE_WIDE } else { DISTANCE };
    let eye = p + f * d + Vec3::new(f.y, -f.x, 0.0) * -0.5 + Vec3::new(0.0, 0.0, 2.5);
    let target = p + Vec3::new(0.0, 0.0, 0.75);
    let look = target - eye;
    let right = Vec3::new(look.y, -look.x, 0.0).normalize_or_zero();
    let eye = eye + right * stage.pan + OFFSET;
    let target = target + right * stage.pan + OFFSET;
    let bevy = |v: Vec3| Vec3::new(v.x, v.z, -v.y);
    for (mut at, mut projection) in &mut cameras {
        *at = Transform::from_translation(bevy(eye)).looking_at(bevy(target), Vec3::Y);
        if let Projection::Perspective(p) = projection.as_mut() {
            p.fov = FOV.to_radians();
        }
    }
}
