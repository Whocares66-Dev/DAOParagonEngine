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
//! poses (673 to 676) and the sounds are made; the crust effects are `crust` below; the unavailable tint is `lighting`'s. The stage's own set is
//! drawn: char_stage's layout (oth999d: floor, three arches, the platform glow), its lamps and lightmaps, by
//! level::spawn_stage_set, and its three figure lights light the clones (DAOLib dev/CHARGEN.md, "The stage the camera
//! looks at"). The stage is the current area while the picker is up (0x00707040, `make_current`): the frame takes its
//! layout's effects and its grade, and the set and the clones its atmosphere's fog, the area's again at the close.
//!
//! Found while making it: a clone's skins name the source's bones (the entity mapping of the copy did not reach
//! `SkinnedMesh::joints`), so the bodies were drawn in the camp and only the weapons (on the clone's own bones) at the
//! stage; `reveal` puts each joint on the clone's bone at the same place in the tree.
//!
//! The pan: `HandleMessage_PanCameraLeftMessage` (0x00765990) takes the rig's position (+0x70) less the orientation's x axis
//! (`Quaternion::GetXAxis`, a unit vector: the camera's right), `PanCameraRightMessage` (0x007659E0) adds it, both through
//! `CameraRig::SetPosition(.., 1.0, 3)`, whose curve 3 is the sine ease below.

use crate::scripting::{ScriptObject, ScriptWorld};
use crate::ui::gui::SharedTree;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::{Install, LevelRoot};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use paragon_core::{crust_step, event_passed};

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
    /// The hero's clone: position and facing (the game's frame).
    hero: Option<(Vec3, Vec3)>,
    /// The pan: along the camera's right, now and wanted; seconds since it began.
    pan: f32,
    pan_from: f32,
    pan_to: f32,
    pan_t: f32,
    /// The level root the stage's set was asked for under (the set is a child of it and goes with it).
    set_for: Option<Entity>,
    /// The stage area's colour grade: char_stage's row of areadata (by its AREA_ID), none where it has none.
    grade: Option<daolib_sys::AreaGrade>,
    /// The area made current before the stage was (`CCArea::ActivateSavingPrevious` 0x00707040 keeps it at the stage's
    /// +0x6E8): its frame effects and grade, given back at the leave (`RestorePreviousActive` 0x00707020). Some while the
    /// stage is current.
    previous: Option<CurrentArea>,
}

/// What `CCArea::SetCurrentFrameEffects` (0x0067B1B0) makes the frame's for the area made current: its frame effects
/// (+0x5F4, to g_frameBufferEffects 0x00C1E8B0) and its colour grade (its areadata curve at +0x6B8, or the default where
/// +0x6CC is 0, with the HSV values its list holds).
#[derive(Clone, Debug, Default)]
struct CurrentArea {
    effects: Vec<daolib_sys::FrameEffect>,
    grade: Option<daolib_sys::AreaGrade>,
}

/// The stage made current while the picker is up and the area played made current again at its close: the frame-effect side
/// of `CCArea::ActivateSavingPrevious` 0x00707040 (the controlled creature's area kept at +0x6E8, then `SetSceneActive`
/// 0x0067C3B0 with true, whose `SetCurrentFrameEffects` 0x0067B1B0 puts the stage's list and curve in force) and of
/// `RestorePreviousActive` 0x00707020 (`SetSceneActive` on the kept area, so its list and curve again). The stage is made
/// current once per opening: the area kept is the one played, never the stage itself. `stage` is none until the stage's set
/// is made (its layout read). The scene switch itself is the set's place in the world and the camera's (`camera` below).
fn make_current(
    up: bool,
    stage: Option<&CurrentArea>,
    previous: &mut Option<CurrentArea>,
    effects: &mut crate::render::frame::AreaFrameEffects,
    grade: &mut crate::render::grade::AreaGradeSetting,
) {
    match (up, previous.is_some(), stage) {
        (true, false, Some(stage)) => {
            *previous = Some(CurrentArea {
                effects: std::mem::replace(&mut effects.0, stage.effects.clone()),
                grade: std::mem::replace(&mut grade.0, stage.grade.clone()),
            });
        }
        (false, true, _) => {
            let kept = previous.take().unwrap_or_default();
            effects.0 = kept.effects;
            grade.0 = kept.grade;
        }
        _ => {}
    }
}

/// The frame's effects and grade while the picker is up: the stage's, the area's again at the close (`make_current`).
fn activate(
    tree: Res<SharedTree>,
    sets: Query<&crate::world::level::StageSet>,
    mut stage: ResMut<PickerStage>,
    mut effects: ResMut<crate::render::frame::AreaFrameEffects>,
    mut grade: ResMut<crate::render::grade::AreaGradeSetting>,
) {
    let up = tree.0.lock().unwrap().picker.is_some();
    // Only an opening or a close writes the resources (`sync_area` rebuilds the frame's lists on their change).
    if up == stage.previous.is_some() {
        return;
    }
    let current = sets.single().ok().map(|set| CurrentArea {
        effects: set.effects.clone(),
        grade: stage.grade.clone(),
    });
    // The set is made a frame after the opening asks for it: the stage is made current once it is there.
    if up && current.is_none() {
        return;
    }
    let stage = &mut *stage;
    make_current(up, current.as_ref(), &mut stage.previous, &mut effects, &mut grade);
}

pub(crate) struct PickerStagePlugin;

impl Plugin for PickerStagePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PickerStage>()
            .add_systems(
                Update,
                (clones, activate, reveal, animate, poses, crust, lighting).chain(),
            )
            .add_systems(PostUpdate, camera.in_set(crate::camera::CameraSystems::Write));
    }
}

/// A row of the `partypicker` table (158) for a creature (0x00767830): the row whose Tag is the creature's tag, else the
/// first row's (the player's: the loop leaves its index 0 where nothing matched).
#[derive(Clone, Debug, Default)]
struct Row {
    /// BlendTree: the `pp_<name>.anb` holding animations 673 to 676 (none for the player's row).
    blend_tree: String,
    /// AddAnimation and RemoveAnimation: the entry's +0x14 and +0x18.
    add_animation: i32,
    remove_animation: i32,
    /// AddSound and RemoveSound: the entry's +0x1C and +0x20 (soundset entries 47 SS_YES and 54 SS_CUSS).
    add_sound: i32,
    remove_sound: i32,
    /// ID: the entry's sort key (0x0076C170), `STAGE_NO_ROW_KEY` where no row has the creature's tag.
    id: i32,
    /// Stature (default 1).
    stature: i64,
    /// VFX: the entry's effect row (+0x2C; only Morrigan's 3042 and Wynne's 3043, the crust rows `fxc_mor_gui_c` and
    /// `fxc_wyn_gui_c`), 0 for none.
    vfx: i32,
}

fn row(install: &daolib_sys::Index, tag: &str) -> Row {
    let of = |r: i32| {
        let cell = |c: &str| install.worksheet_cell(158, r, c).ok();
        let number = |c: &str| cell(c).and_then(|c| c.number());
        Some(Row {
            blend_tree: cell("BlendTree")
                .and_then(|c| c.text().map(str::to_owned))
                .unwrap_or_default(),
            add_animation: number("AddAnimation").unwrap_or(0.0) as i32,
            remove_animation: number("RemoveAnimation").unwrap_or(0.0) as i32,
            add_sound: number("AddSound").unwrap_or(0.0) as i32,
            remove_sound: number("RemoveSound").unwrap_or(0.0) as i32,
            id: number("ID").map_or(paragon_core::STAGE_NO_ROW_KEY, |n| n as i32),
            stature: number("Stature").map_or(1, |s| s as i64),
            vfx: number("VFX").unwrap_or(0.0) as i32,
        })
        .zip(cell("Tag").and_then(|c| c.text().map(str::to_owned)))
    };
    let mut first = None;
    for r in 0..64 {
        let Some((row, row_tag)) = of(r) else { break };
        if r == 0 {
            first = Some(row.clone());
        }
        if row_tag.eq_ignore_ascii_case(tag) {
            return row;
        }
    }
    // No row of the creature's: row 0's anim/sound/blend tree (0x00767830), but the entry's key stays unset (0x0076C170 reads
    // the ID only from a matching row).
    let none = Row {
        id: paragon_core::STAGE_NO_ROW_KEY,
        ..Row::default()
    };
    first
        .map(|f| Row {
            id: paragon_core::STAGE_NO_ROW_KEY,
            ..f
        })
        .unwrap_or(Row { stature: 1, ..none })
}

/// The clones made when the picker opens (the pool's creatures: the hero, the chosen, the offered) and destroyed when it
/// closes (Leave, 0x0076BEC0).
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
        let area = crate::world::area::Area::read(&install.0, "char_stage").ok();
        // The stage area's own grade, as an area's load finds it (transition.rs): its AREA_ID's row of areadata.
        stage.grade = area
            .as_ref()
            .and_then(|a| a.area_id)
            .and_then(|id| crate::render::grade::of_area(&install.0, id).ok());
        let layout = area.map_or_else(|| "oth999d".to_owned(), |a| a.layout);
        commands.run_system_cached_with(crate::world::level::spawn_stage_set, (root, layout, OFFSET));
    }
    // The pool's every creature, the hero first: the build (0x0076C170) makes a clone for each of party+0x244's creatures
    // (skipping only one whose +0x610 byte is set) and marks the hero's entry (+0x10); the camera (0x007672C0) is placed from
    // that entry's clone, and the stage has a `char_player` mark for it. So the hero stands on the stage with the followers.
    let ids: Vec<u32> = {
        let t = tree.0.lock().unwrap();
        let picker = t.picker.as_ref().unwrap();
        let mut ids = vec![world.0.hero()];
        let offered = paragon_core::screens::picker_offered(&world.0, &picker.order);
        for o in picker.chosen.iter().copied().chain(offered) {
            if o != paragon_core::screens::PICKER_FREE && !ids.contains(&o) {
                ids.push(o);
            }
        }
        ids
    };
    // The figures go to their marks in the order of 0x0076AE90's sort: by the table row's ID, stably.
    let ids: Vec<u32> = {
        let mut keyed: Vec<(u32, i32)> = ids
            .into_iter()
            .map(|id| {
                let key = world.0.get(id).map_or(paragon_core::STAGE_NO_ROW_KEY, |o| {
                    row(&install.0, &o.tag.to_ascii_lowercase()).id
                });
                (id, key)
            })
            .collect();
        paragon_core::order_stage_entries(&mut keyed);
        keyed.into_iter().map(|e| e.0).collect()
    };
    stage.made = true;
    let area = crate::world::area::Area::read(&install.0, "char_stage").ok();
    let marks: Vec<&crate::world::area::Placed> = area.iter().flat_map(|a| a.waypoints.iter()).collect();
    let mut used: Vec<usize> = Vec::new();
    for id in ids {
        let Some(object) = world.0.get(id) else { continue };
        let tag = object.tag.to_ascii_lowercase();
        let named = format!("char_{tag}");
        let by_name = marks.iter().position(|m| m.tag.eq_ignore_ascii_case(&named));
        let prefix = match row(&install.0, &tag).stature {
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
        // The entry's clone takes the mark's place and its orientation vector as it is (`SortAndPlaceEntries` 0x0076AE90:
        // `SetPosition` and `CCObject::SetOrientation` at 0x0076B3A0 with the waypoint's +0x120 and +0x130, the loaded
        // quaternion's y axis), (0, 0, 0) with no mark; the model turns by its yaw alone (0x00A5CBE0) and the camera
        // (0x007672C0) reads the hero's vector.
        let (at, forward) = match mark {
            Some(i) => {
                used.push(i);
                let q = marks[i].turn;
                (marks[i].at, q.core().y_axis().glam())
            }
            None => (Vec3::ZERO, Vec3::ZERO),
        };
        let yaw = f32::atan2(-forward.x, forward.y);
        if id == world.0.hero() {
            stage.hero = Some((at, forward));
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
                    bevy::animation::AnimationTargetId,
                    MeshMaterial3d<crate::render::material::DaoStatic>,
                    bevy::mesh::MeshTag,
                    MeshMaterial3d<crate::render::material::DaoCharacter>,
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
    mut materials: Query<&mut MeshMaterial3d<crate::render::material::DaoCharacter>>,
    mut characters: ResMut<Assets<crate::render::material::DaoCharacter>>,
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

/// An animation row's `TransitionTo` (FUN_005CA6B0, anim_base column 0xFFC372E7), 1 (the pause) where it has none
/// (FUN_00766AB0 plays 1 for a 0).
fn transition_to(install: &daolib_sys::Index, animation: i32) -> i32 {
    match install.table_number("anim_base.gda", animation, "TransitionTo") {
        Ok(n) if n as i32 != 0 => n as i32,
        _ => 1,
    }
}

/// How an animation is faded in: the play call's blend argument (DAOLib dev/ANIMATION.md, "Blend"): -1.0 at once, -2.0 over
/// a fifth of the clip's length, a positive number a rate (weight a second).
#[derive(Clone, Copy)]
enum Blend {
    Instant,
    Fifth,
    Rate(f32),
}

/// The Done handler's blend when a one-shot's TransitionTo takes over (0x00696C50, 3.0).
const DONE_BLEND: f32 = 3.0;

/// One animation of a clone's mix: its weight going to a target, and its own clock.
struct Layer {
    node: bevy::animation::graph::AnimationNodeIndex,
    weight: f32,
    to: f32,
    rate: f32,
    t: f32,
    len: f32,
    repeat: bool,
}

/// A clip of a clone: its node, length and whether it loops.
type Clip = (bevy::animation::graph::AnimationNodeIndex, f32, bool);

/// A clone's poses (the engine's, FUN_00766AB0, FUN_00766040 and FUN_007661B0): its entry's state, the clips it can play by
/// anim_base row (the pause 1 and the party poses 673 to 676 of its `pp_<name>.anb`), and the mix now.
///
/// The clones' animation runs on the real clock, here by hand (the engine updates the clones every frame whatever the world
/// does, 0x00765880; the app's virtual clock is held while the picker is up, gui_party.rs `hold`, and Bevy's own advance
/// and transitions run on it).
#[derive(Component)]
struct PickerPose {
    id: u32,
    /// The entry's state now: 1 chosen, 2 available, 3 unavailable, 7 locked.
    state: i32,
    row: Row,
    clips: std::collections::HashMap<i32, Clip>,
    layers: Vec<Layer>,
    /// The TransitionTo a one-shot goes on to, and the seconds until its clip is done.
    then: Option<(i32, f32)>,
    /// By clip node: the seconds of its animation event 8 whose string is not 0 (`CCCreature::OnAnimationEvent` 0x006C0BF0 files
    /// the string's integer at the creature's +0xCF4).
    crust_events: std::collections::HashMap<bevy::animation::graph::AnimationNodeIndex, Vec<f32>>,
    /// +0xCF4 is set: an event 8 has played since the entry's update last took it (0x007658D4).
    crust_flag: bool,
    /// The entry's effect (+0x30): the entity of the placed effect, none for -1.
    effect: Option<Entity>,
    /// Whether the entry was picked at the last effect step; none before the first (the opening poses').
    crust_picked: Option<bool>,
}

impl PickerPose {
    fn play(&mut self, animation: i32, blend: Blend) {
        let Some(&(node, len, repeat)) = self.clips.get(&animation) else {
            return;
        };
        // The same clip asked again neither restarts nor blends (0x00A5FA21).
        if self.layers.iter().any(|l| l.node == node && l.to == 1.0) {
            return;
        }
        let seconds = match blend {
            Blend::Instant => 0.0,
            Blend::Fifth => 0.2 * len,
            Blend::Rate(r) => 1.0 / r,
        };
        let rate = if seconds > 0.0 { 1.0 / seconds } else { 1.0e6 };
        let from = self.layers.iter().find(|l| l.node == node).map_or(0.0, |l| l.weight);
        self.layers.retain(|l| l.node != node);
        for l in &mut self.layers {
            l.to = 0.0;
            l.rate = rate;
            if seconds == 0.0 {
                l.weight = 0.0;
            }
        }
        self.layers.push(Layer {
            node,
            weight: if seconds == 0.0 { 1.0 } else { from },
            to: 1.0,
            rate,
            t: 0.0,
            len,
            repeat,
        });
    }

    /// A play of a one-shot row, its TransitionTo to take over when the clip is done.
    fn play_then(&mut self, install: &daolib_sys::Index, animation: i32, blend: Blend) {
        self.play(animation, blend);
        if let Some(&(_, len, repeat)) = self.clips.get(&animation)
            && !repeat
        {
            self.then = Some((transition_to(install, animation), len));
        }
    }

    fn tick(&mut self, dt: f32, player: &mut AnimationPlayer) {
        for l in &mut self.layers {
            let before = l.t;
            let step = l.rate * dt;
            l.weight = if l.weight < l.to {
                (l.weight + step).min(l.to)
            } else {
                (l.weight - step).max(l.to)
            };
            l.t = if l.repeat {
                (l.t + dt) % l.len.max(1e-3)
            } else {
                (l.t + dt).min((l.len - 1e-3).max(0.0))
            };
            if let Some(at) = self.crust_events.get(&l.node)
                && at.iter().any(|&e| event_passed(before, l.t, l.len, l.repeat, e))
            {
                self.crust_flag = true;
            }
        }
        self.layers.retain(|l| {
            let keep = l.weight > 0.0 || l.to > 0.0;
            if !keep {
                player.stop(l.node);
            }
            keep
        });
        for l in &self.layers {
            if !player.is_playing_animation(l.node) {
                let active = player.play(l.node);
                if l.repeat {
                    active.repeat();
                }
            }
            if let Some(active) = player.animation_mut(l.node) {
                active.set_weight(l.weight).set_speed(0.0).set_seek_time(l.t);
            }
        }
    }
}

/// The clones' clips and the opening poses (FUN_00766AB0): a chosen or locked entry rests in the TransitionTo of its
/// AddAnimation (673, so 674), any other in the RemoveAnimation's (675, so 676), the player's row (1) in the pause; the
/// clips of the row's `pp_<name>.anb` and the creature's own pause. Played at once (blend -1.0).
fn animate(
    install: Res<Install>,
    world: Res<ScriptWorld>,
    tree: Res<SharedTree>,
    figures: Query<(Entity, &PickerClone, &CloneOf), (With<Revealed>, Without<PickerPose>)>,
    sources: Query<(&crate::world::level::ClipTree, &crate::world::level::ClipRest)>,
    children: Query<&Children>,
    targets: Query<(), With<bevy::animation::AnimationTargetId>>,
    mut clips: ResMut<Assets<AnimationClip>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut commands: Commands,
) {
    let (chosen, locked) = {
        let t = tree.0.lock().unwrap();
        let Some(picker) = t.picker.as_ref() else { return };
        (picker.chosen.clone(), picker.locked.clone())
    };
    for (figure, PickerClone(id), source) in &figures {
        let Ok((look, rest)) = sources.get(source.0) else {
            continue;
        };
        let Some(object) = world.0.get(*id) else { continue };
        let row = row(&install.0, &object.tag);
        let mut handles = Vec::new();
        let mut rows = Vec::new();
        let mut events8: Vec<Vec<f32>> = Vec::new();
        let mut add = |animation: i32, file: Option<String>| {
            let Some(file) = file else { return };
            let Ok(clip) = crate::creature::anim::read_clip(&install.0, &file) else {
                return;
            };
            let repeat = install
                .0
                .table_number("anim_base.gda", animation, "Type")
                .is_ok_and(|t| t as i32 & 1 != 0);
            handles.push(clips.add(crate::creature::anim::bevy_clip(&clip, &rest.0)));
            rows.push((animation, clip.length, repeat));
            events8.push(crust_event_times(&install.0, &file));
        };
        add(1, install.0.anim_clip(look.appearance, look.gender, 1));
        if !row.blend_tree.is_empty() {
            for animation in 673..=676 {
                add(animation, install.0.anim_clip_in_tree(&row.blend_tree, animation));
            }
        }
        if handles.is_empty() {
            continue;
        }
        let (graph, nodes) = AnimationGraph::from_clips(handles);
        let state = paragon_core::screens::picker_state(&world.0, &chosen, &locked, *id);
        let crust_events = nodes
            .iter()
            .copied()
            .zip(events8)
            .filter(|(_, e)| !e.is_empty())
            .collect();
        let mut pose = PickerPose {
            id: *id,
            state,
            row: row.clone(),
            clips: rows
                .iter()
                .zip(&nodes)
                .map(|(&(a, len, repeat), &n)| (a, (n, len, repeat)))
                .collect(),
            layers: Vec::new(),
            then: None,
            crust_events,
            crust_flag: false,
            effect: None,
            crust_picked: None,
        };
        let opening = if matches!(state, 1 | 7) {
            row.add_animation
        } else {
            row.remove_animation
        };
        pose.play(transition_to(&install.0, opening), Blend::Instant);
        info!(
            "party picker: stage: {} state {state}: opens in row {} of {:?}, clips {:?}",
            object.tag,
            transition_to(&install.0, opening),
            row.blend_tree,
            rows.iter().map(|r| r.0).collect::<Vec<_>>()
        );
        // The copy's bones are driven by this figure's player.
        for bone in children.iter_descendants(figure) {
            if targets.contains(bone) {
                commands.entity(bone).insert(bevy::animation::AnimatedBy(figure));
            }
        }
        commands.entity(figure).insert((
            AnimationPlayer::default(),
            AnimationGraphHandle(graphs.add(graph)),
            pose,
        ));
    }
}

/// A line of the entry's soundset on the clone, at most once in 0.1 s (0x00C0D718): the Select (FUN_00766040) and Deselect
/// (FUN_007661B0) functions play the row's AddSound and RemoveSound through ForScript_PlaySoundSet (0x006B5740) with
/// probability 1.0, which the world's sound requests carry to the host. No sound for a refusal (FUN_00768AE0 plays none).
const SOUND_GAP: f64 = 0.1;

/// The poses and their changes: an entry that becomes chosen plays its AddAnimation (673) at blend -2.0 and goes on to
/// its TransitionTo (674) as the clip is done (the Done handler, blend 3.0), with AddSound (SS_YES); one that is let go the
/// RemoveAnimation (675, then 676) and RemoveSound (SS_CUSS).
fn poses(
    time: Res<Time<Real>>,
    install: Res<Install>,
    tree: Res<SharedTree>,
    mut world: ResMut<ScriptWorld>,
    mut figures: Query<(&mut PickerPose, &mut AnimationPlayer)>,
    mut last_sound: Local<f64>,
) {
    let (chosen, locked) = {
        let t = tree.0.lock().unwrap();
        let Some(picker) = t.picker.as_ref() else { return };
        (picker.chosen.clone(), picker.locked.clone())
    };
    let dt = time.delta_secs();
    let now = time.elapsed_secs_f64();
    for (mut pose, mut player) in &mut figures {
        let state = paragon_core::screens::picker_state(&world.0, &chosen, &locked, pose.id);
        let before = pose.state;
        pose.state = state;
        let picked = |s: i32| matches!(s, 1 | 7);
        let sound = if picked(state) && !picked(before) {
            let animation = pose.row.add_animation;
            pose.play_then(&install.0, animation, Blend::Fifth);
            Some(pose.row.add_sound)
        } else if !picked(state) && picked(before) {
            let animation = pose.row.remove_animation;
            pose.play_then(&install.0, animation, Blend::Fifth);
            Some(pose.row.remove_sound)
        } else {
            None
        };
        if let Some(entry) = sound {
            info!(
                "party picker: stage: {} {before} -> {state}, sound entry {entry}",
                pose.id
            );
        }
        if let Some(entry) = sound
            && now - *last_sound > SOUND_GAP
        {
            *last_sound = now;
            world.0.interface.sounds.push(paragon_core::SoundRequest::SoundSet {
                creature: pose.id,
                entry,
                probability: 1.0,
                force: false,
            });
        }
        if let Some((next, left)) = pose.then {
            if left - dt <= 0.0 {
                pose.then = None;
                pose.play(next, Blend::Rate(DONE_BLEND));
            } else {
                pose.then = Some((next, left - dt));
            }
        }
        pose.tick(dt, &mut player);
    }
}

/// The animation event that sets a creature's +0xCF4 (`CCCreature::OnAnimationEvent` 0x006C0BF0, case 8: the event's string
/// to an integer by `ForScript_StringToInt`). The entry's update (`PartyPickerEntry::Update` 0x007658D4) takes a non-zero one
/// and ends its effect.
const CRUST_EVENT: u32 = 8;

/// The seconds of a clip's events that set the flag: id 8 with a string whose integer is not 0 (`<stem>.evt`).
fn crust_event_times(install: &daolib_sys::Index, file: &str) -> Vec<f32> {
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    install
        .read(&format!("{stem}.evt"))
        .ok()
        .and_then(|b| daolib_sys::clip_events(&b).ok())
        .unwrap_or_default()
        .into_iter()
        // The text read as `_wcstol(str, &end, 0)` reads it (0x004C0975).
        .filter(|e| e.id == CRUST_EVENT && paragon_core::wcstol(&e.text) != 0)
        .map(|e| e.time as f32)
        .collect()
}

/// The crust effects of the clones (`PartyPickerEntry::PlaceEffect` and `EndEffect`): Morrigan's and Wynne's rows (VFX 3042 and
/// 3043) place their crust effect on the clone while it is picked or locked, held unstarted until the pose's event 8
/// starts it at its cast; a clone let go has it removed by the next event 8. Its hooks are the clone's own (a crust row draws on an owner
/// with hooks only, as `start_effects` has it).
fn crust(
    mut commands: Commands,
    world: Res<ScriptWorld>,
    install: Res<Install>,
    definitions: Res<crate::world::level::MaterialDefinitions>,
    look: Res<crate::render::render_path::AreaLook>,
    mut library: ResMut<crate::render::vfx::asset::EffectLibrary>,
    mut assets: crate::render::vfx::materials::VfxAssets,
    roots: Query<Entity, With<LevelRoot>>,
    children: Query<&Children>,
    hooks: Query<&crate::creature::model_parts::CrustHook>,
    mut figures: Query<(Entity, &mut PickerPose)>,
    mut effects: Query<&mut crate::render::vfx::playing::VisualEffect>,
) {
    use crate::render::vfx::playing::{advance_phase, end, spawn_visual, start_held_effect};
    let Ok(level_root) = roots.single() else { return };
    for (figure, mut pose) in &mut figures {
        let picked = matches!(pose.state, 1 | 7);
        let opening = pose.crust_picked.is_none();
        let was_picked = pose.crust_picked.unwrap_or(picked);
        pose.crust_picked = Some(picked);
        let flag = std::mem::take(&mut pose.crust_flag);
        let step = crust_step(
            pose.row.vfx > 0,
            opening,
            picked,
            was_picked,
            pose.effect.is_some(),
            flag,
        );
        let mut placed = None;
        if step.place {
            let appearance = world.0.get(pose.id).map_or(0, |o| o.appearance);
            let size = if appearance > 0 {
                library.space_of(&install.0, appearance)
            } else {
                0.0
            };
            if let Some((asset, scale)) = library.effect(
                &install.0,
                &definitions.0,
                &mut assets,
                &look,
                i64::from(pose.row.vfx),
                size,
            ) {
                let owner_hooks: Vec<(u8, Entity)> = children
                    .iter_descendants(figure)
                    .filter_map(|e| hooks.get(e).ok().map(|h| (h.0, e)))
                    .collect();
                if !(asset.row.crust && owner_hooks.is_empty()) {
                    let mut effect = crate::render::vfx::start::spawn_effect(
                        &mut commands,
                        &mut assets.meshes,
                        asset,
                        figure,
                        &owner_hooks,
                        level_root,
                        None,
                        scale,
                    );
                    effect.hold = true;
                    placed = Some(effect);
                }
            }
        }
        // `EndEffect(immediate)` (0x00765400, `SetOpeningPoses`' PUSH 1 at 0x00766BA8): after the start, `AdvancePhase` once
        // more (0x0076545C), past the phase the start gave.
        let immediate = opening && picked;
        if let Some(mut effect) = placed {
            if step.start {
                start_held_effect(&mut effect);
                if immediate {
                    advance_phase(&mut effect);
                }
            }
            let name = Name::new(format!("vfx {} on picker clone {}", pose.row.vfx, pose.id));
            pose.effect = Some(spawn_visual(&mut commands, name, effect));
        } else if let Some(e) = pose.effect {
            if step.remove {
                end(&mut commands, e);
                pose.effect = None;
            } else if step.start
                && let Ok(mut effect) = effects.get_mut(e)
            {
                start_held_effect(&mut effect);
                if immediate {
                    advance_phase(&mut effect);
                }
            }
        }
    }
}

/// The unavailable entry's tint amount (0x00C0D700, the float 0.85): `PartyPickerEntry::RefreshTint` (0x00765830, and its twin 0x00765950) gives an entry in state 3 this and the
/// others 0, with the colour at 0x00C374B0 (three floats nothing writes: black).
const UNAVAILABLE_TINT: f32 = 0.85;

/// The stage's lights on the figures' character materials: the three figure lights of the stage level's `_lc` layout
/// (oth999d_0_lc, affect domain 1: char_001 to char_003) and its layout's ambient, as the engine's light list gives a
/// figure in that area. The rest (no sun in a room level; the probe near black) is as `gui_portrait::light` leaves it.
/// And the entry's tint (`PartyPickerEntry::RefreshTint` 0x00765830 to `SetTint` 0x00765470: the model's `SetTintColor` 0x00A5D730 and
/// `SetColorAlpha` 0x00A5D780, `Object::SetTintColor` 0x00546920 and `SetTintAlpha` 0x00546970, `ApplyTintColor` 0x005452C0, each
/// mesh node's `ObjectNodeMesh::SetTintColor` 0x0055A970): the material's mml_vTintColor, which the character shaders divide the
/// colour by (rgb) and fade (alpha).
fn lighting(
    sets: Query<&crate::world::level::StageSet>,
    figures: Query<(Entity, Option<&PickerPose>), With<PickerClone>>,
    children: Query<&Children>,
    materials: Query<&MeshMaterial3d<crate::render::material::DaoCharacter>>,
    mut characters: ResMut<Assets<crate::render::material::DaoCharacter>>,
) {
    let Ok(set) = sets.single() else { return };
    let mut lights = [(Vec3::ZERO, 0.0, Vec3::ZERO); 3];
    for (slot, light) in lights.iter_mut().zip(&set.fills) {
        *slot = *light;
    }
    for (figure, pose) in &figures {
        let amount = if pose.is_some_and(|p| p.state == 3) {
            UNAVAILABLE_TINT
        } else {
            0.0
        };
        for part in children.iter_descendants(figure) {
            if let Ok(handle) = materials.get(part)
                && let Some(mut material) = characters.get_mut(&handle.0)
            {
                crate::ui::portrait::light(&mut material.params, &lights);
                material.params.ambient = set.ambient.extend(material.params.ambient.w);
                material.params.tint = Vec4::new(0.0, 0.0, 0.0, amount);
                // The stage scene's fog, not the area's the figure was copied from: the constants a character's material
                // is made with (level.rs), the colour and the intensity squared, one less the cap, the flag; none, the flag off.
                match set.fog {
                    Some((colour, intensity, cap)) => {
                        material.params.fog_colour = colour.extend(intensity * intensity);
                        material.params.fog.x = 1.0 - cap;
                        material.params.fog.y = 1.0;
                    }
                    None => {
                        material.params.fog_colour = Vec4::ZERO;
                        material.params.fog.x = 0.0;
                        material.params.fog.y = 0.0;
                    }
                }
            }
        }
    }
}

/// The camera over the stage while the picker is up (its pose; the rig gives back what it found at the leave, camera/rig.rs).
fn camera(
    time: Res<Time<Real>>,
    mut stage: ResMut<PickerStage>,
    tree: Res<SharedTree>,
    window: Query<&Window, With<PrimaryWindow>>,
    rig: Res<crate::camera::CameraRig>,
    mut pose: ResMut<crate::camera::CameraPose>,
) {
    if *rig != crate::camera::CameraRig::Picker {
        return;
    }
    let Some((p, f)) = stage.hero.filter(|_| stage.made) else {
        return;
    };
    // PanCameraLeft and PanCameraRight, the movie's messages, queued by gui_party.rs.
    let pans: Vec<f32> = std::mem::take(&mut tree.0.lock().unwrap().picker.as_mut().unwrap().pans);
    for by in pans {
        stage.pan_from = stage.pan;
        // The new target is the rig's position now (+0x70, which the blend writes each frame) one pan along, replacing
        // the blend under way (0x007659B2, 0x00765A02).
        stage.pan_to = stage.pan + by * PAN;
        stage.pan_t = 0.0;
    }
    // The pan, over a second, eased.
    if stage.pan_t < PAN_SECONDS {
        stage.pan_t = (stage.pan_t + time.delta_secs()).min(PAN_SECONDS);
        // SetPosition's curve 3 (0x007659B9, 0x00765A09): UpdatePositionBlend gives 2 * (SineEase(0.5 + t / 2) - 0.5) over the
        // table at 0x00AF16A8, (1 - cos(pi x)) / 2, which is sin(pi t / 2): fast first, stopping at the end.
        let k = (std::f32::consts::FRAC_PI_2 * stage.pan_t / PAN_SECONDS).sin();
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
    pose.set(
        Transform::from_translation(crate::coords::to_bevy(eye)).looking_at(crate::coords::to_bevy(target), Vec3::Y),
        FOV.to_radians(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::frame::AreaFrameEffects;
    use crate::render::grade::AreaGradeSetting;

    /// Fixture: an area's frame effect, by its name alone.
    fn effect(name: &str) -> daolib_sys::FrameEffect {
        daolib_sys::FrameEffect {
            name: name.to_owned(),
            parameters: Vec::new(),
        }
    }

    /// Fixture: an area's grade, by its curve's name alone (the identity's HSV values).
    fn grade(curve: &str) -> daolib_sys::AreaGrade {
        daolib_sys::AreaGrade {
            curve: curve.to_owned(),
            brightness: 1.0,
            contrast: 1.0,
            hue: 0.0,
            saturation: 1.0,
        }
    }

    fn names(effects: &AreaFrameEffects) -> Vec<&str> {
        effects.0.iter().map(|e| e.name.as_str()).collect()
    }

    fn curve(setting: &AreaGradeSetting) -> Option<&str> {
        setting.0.as_ref().map(|g| g.curve.as_str())
    }

    /// `CCArea::ActivateSavingPrevious` 0x00707040 makes the stage current through `SetSceneActive` 0x0067C3B0, whose
    /// `SetCurrentFrameEffects` 0x0067B1B0 puts the stage's own list (+0x5F4) and curve in force, the default curve where the
    /// stage has none (+0x6CC 0); `RestorePreviousActive` 0x00707020 makes the area kept at +0x6E8 current again, its list and
    /// curve with it.
    #[test]
    fn the_stage_is_current_while_the_picker_is_up_and_the_area_played_again_at_its_close() {
        let stage = CurrentArea {
            effects: vec![effect("da_bloom"), effect("da_hsvmatrix")],
            grade: None,
        };
        let mut effects = AreaFrameEffects(vec![effect("da_bloom")]);
        let mut setting = AreaGradeSetting(Some(grade("cc_camp")));
        let mut previous = None;

        make_current(true, Some(&stage), &mut previous, &mut effects, &mut setting);
        assert_eq!(names(&effects), ["da_bloom", "da_hsvmatrix"]);
        assert_eq!(curve(&setting), None, "the stage has no curve: the default's");

        // Every frame the picker stays up: the area kept is still the one played, not the stage.
        make_current(true, Some(&stage), &mut previous, &mut effects, &mut setting);
        assert_eq!(
            previous
                .as_ref()
                .and_then(|p| p.grade.as_ref())
                .map(|g| g.curve.as_str()),
            Some("cc_camp")
        );

        make_current(false, Some(&stage), &mut previous, &mut effects, &mut setting);
        assert_eq!(names(&effects), ["da_bloom"]);
        assert_eq!(curve(&setting), Some("cc_camp"));
        assert!(previous.is_none());
    }

    /// Until the stage's set is made there is no stage to make current: the area played stays in force, and none is kept.
    #[test]
    fn nothing_is_made_current_before_the_stage_is_read() {
        let mut effects = AreaFrameEffects(vec![effect("da_bloom")]);
        let mut setting = AreaGradeSetting(Some(grade("cc_camp")));
        let mut previous = None;
        make_current(true, None, &mut previous, &mut effects, &mut setting);
        assert!(previous.is_none());
        assert_eq!(names(&effects), ["da_bloom"]);
        assert_eq!(curve(&setting), Some("cc_camp"));
    }
}
