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
//! picker is up (the sky follows the camera). The clones are `CreateStageClone`'s (0x007662A0, core's `create_stage_clone`):
//! each a figure of its own drawn from the follower's looks with its helmet off (as the portraits' studio draws its sitter,
//! portrait.rs), its look-at on the stage's camera (`look`), wearing the follower's paperdoll effects; not yet the engine's
//! blend trees; the
//! poses (673 to 676) and the sounds are made; the crust effects are `crust` below; the unavailable tint is `lighting`'s. The stage's own set is
//! drawn: char_stage's layout (oth999d: floor, three arches, the platform glow), its lamps and lightmaps, by
//! level::spawn_stage_set, and its three figure lights light the clones (DAOLib dev/CHARGEN.md, "The stage the camera
//! looks at"). The stage is the current area while the picker is up (0x00707040, `activate`): the frame
//! takes its layout's effects and its grade, and the set and the clones its atmosphere's fog, the area's again at the close.
//!
//! The pan: `HandleMessage_PanCameraLeftMessage` (0x00765990) and `PanCameraRightMessage` (0x007659E0) are core's
//! (`panels::party`), kept by the movie's message and made on the game's one rig by `camera`, which places the rig on the
//! stage and runs its blends.

use crate::scripting::rules;
use crate::ui::gui::SharedTree;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::{Install, LevelRoot};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use paragon_core::game::party::picker_stage::crust_step;
use paragon_core::game::party::picker_stage::event_passed;
use paragon_data::tables::Tables;

/// Where the stage is in the game's frame, from the camp (the camp's areas are a few hundred metres across).
const OFFSET: Vec3 = Vec3::new(3000.0, 0.0, 0.0);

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
    /// The game's rig is placed on the stage (`SetStageCamera` 0x007672C0): once per opening.
    placed: bool,
    /// The level root the stage's set was asked for under (the set is a child of it and goes with it).
    set_for: Option<Entity>,
    /// The stage area's colour grade: char_stage's row of areadata (by its AREA_ID), none where it has none.
    grade: Option<paragon_data::tables::AreaGrade>,
    /// The area made current before the stage was (`CCArea::ActivateSavingPrevious` 0x00707040 keeps it at the stage's
    /// +0x6E8), made current again at the leave (`RestorePreviousActive` 0x00707020); some while the stage is current.
    previous: Option<Option<String>>,
}

/// The name the stage's frame effects are kept under: the module's stage area's.
const STAGE_AREA: &str = paragon_core::world::area::DEFAULT_CHAR_STAGE_NAME;

/// The frame's effects while the picker is up: the stage's list made once and made current, the area played's made
/// current again at the close (`CCArea::ActivateSavingPrevious` 0x00707040: `SetSceneActive(true)` 0x0067C3B0 then
/// `SetFocusObject` 0x0067F5C0 on the stage, which finds its list current and eases nothing; `RestorePreviousActive`
/// 0x00707020: `SetSceneActive(true)` on the area kept). Neither list is made again, so what a script set on the area
/// played is there at the close.
fn activate(
    tree: Res<SharedTree>,
    sets: Query<&crate::world::level::stage_set::StageSet>,
    install: Res<Install>,
    mut stage: ResMut<PickerStage>,
    mut effects: ResMut<paragon_core::rendering::frame_effects::FrameEffects>,
) {
    let up = tree.0.lock().unwrap().picker.is_some();
    if up == stage.previous.is_some() {
        return;
    }
    let effects = &mut *effects;
    if up {
        // The set is made a frame after the opening asks for it: the stage is made current once it is there.
        let Ok(set) = sets.single() else { return };
        crate::render::frame::load_area(effects, STAGE_AREA, &set.effects, stage.grade.as_ref(), &install.0);
        stage.previous = Some(effects.current_area().map(str::to_owned));
        effects.set_scene_active(STAGE_AREA);
        effects.select_for_focus(STAGE_AREA);
    } else if let Some(Some(played)) = stage.previous.take() {
        effects.set_scene_active(&played);
    }
}

pub(crate) struct PickerStagePlugin;

impl Plugin for PickerStagePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PickerStage>()
            .add_systems(
                Update,
                (
                    clone_looks.pipe(clones),
                    activate,
                    reveal,
                    clone_states.pipe(animate),
                    pose_states.pipe(poses),
                    crust,
                    lighting,
                )
                    .chain()
                    .in_set(crate::frame::InterfaceUpdateSet),
            )
            .add_systems(PostUpdate, camera.in_set(crate::camera::CameraSystems::Write))
            // The entries' update is the mode's (`GameModePartyPicker::Update` 0x0076C720), before the interface's.
            .add_systems(Update, look.in_set(crate::frame::ModeUpdateSet))
            // The parts' pose after the clips are written and before the bones' places are made, as the creatures' look-at is.
            .add_systems(
                PostUpdate,
                pose_looks
                    .after(bevy::app::AnimationSystems)
                    .after(crate::creature::lookat::look_at)
                    .before(bevy::transform::TransformSystems::Propagate),
            );
    }
}

/// What a clone's poses read of its entry: the blend tree and effect row `BuildEntries` (0x0076C170, core's `build_entries`)
/// gave it, and the animations and sounds [`entry_row`] (`ReadEntryRows` 0x00767830, the module's table) reads, 0 until it
/// has.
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
    /// VFX: the entry's effect row (+0x2C; only Morrigan's 3042 and Wynne's 3043, the crust rows `fxc_mor_gui_c` and
    /// `fxc_wyn_gui_c`), 0 for none.
    vfx: i32,
}

/// An entry's AddAnimation, RemoveAnimation, AddSound and RemoveSound as `ReadEntryRows` (0x00767830, core's
/// `read_entry_rows`) reads them: from the module's picker table (`table`, found by name), its rows by index; none where
/// there is no such table (0x007678DE: the entry is left as it is). A cell's number is the int the table's getter (slot
/// +0x48) writes, and a cell that is no number a read that writes nothing.
fn entry_row(
    install: &daolib_sys::Index,
    table: &str,
    tag: Option<&str>,
) -> Option<paragon_core::gui::panels::party::EntryRow> {
    paragon_core::gui::panels::party::read_entry_rows(table, tag, |name| {
        let worksheet = paragon_data::install_data::worksheet_named(install, name)?;
        let ids = install.worksheet_rows(worksheet).unwrap_or_default();
        let tags: Vec<Option<String>> = ids
            .iter()
            .map(|&id| {
                install
                    .worksheet_cell_hashed(worksheet, id, paragon_core::gui::panels::party::ENTRY_TAG_COLUMN)
                    .ok()
                    .and_then(|c| c.text().map(str::to_owned))
            })
            .collect();
        Some((tags, move |index: usize, column: u32| {
            let cell = install
                .worksheet_cell_hashed(worksheet, *ids.get(index)?, column)
                .ok()?;
            cell.number().map(|n| n as i32)
        }))
    })
}

/// The stage's entries as `BuildEntries` (0x0076C170, core's `build_entries`) makes them, from the module's picker table
/// (`table`, found by name; none where there is no such table): its rows by index, each row's Tag, and a cell's int (the
/// number the table's getter, slot +0x48, writes) or string (slot +0x40), a cell of neither kind a read that writes nothing.
pub(crate) fn build_entries(
    install: &daolib_sys::Index,
    world: &paragon_core::world::World,
    table: &str,
) -> Option<paragon_core::gui::panels::party::BuiltEntries> {
    paragon_core::gui::panels::party::build_entries(world, table, |name| {
        let worksheet = paragon_data::install_data::worksheet_named(install, name)?;
        let ids = install.worksheet_rows(worksheet).unwrap_or_default();
        let tags = ids
            .iter()
            .map(|&id| {
                install
                    .worksheet_cell_hashed(worksheet, id, paragon_core::gui::panels::party::ENTRY_TAG_COLUMN)
                    .ok()
                    .and_then(|c| c.text().map(str::to_owned))
            })
            .collect();
        let int_ids = ids.clone();
        let int = move |index: usize, column: u32| {
            let cell = install
                .worksheet_cell_hashed(worksheet, *int_ids.get(index)?, column)
                .ok()?;
            cell.number().map(|n| n as i32)
        };
        let text = move |index: usize, column: u32| {
            let cell = install
                .worksheet_cell_hashed(worksheet, *ids.get(index)?, column)
                .ok()?;
            cell.text().map(str::to_owned)
        };
        Some((tags, int, text))
    })
}

/// A clone [`clone_looks`] made ready from its source for [`clones`] to make: its object, its tag, the mark's place and
/// orientation vector, its yaw, its looks and its paperdoll effects.
struct CloneLook {
    id: u32,
    tag: String,
    at: Vec3,
    forward: Vec3,
    yaw: f32,
    file: String,
    look: Option<daolib_sys::Look>,
    effects: Vec<i64>,
}

/// What [`clone_looks`] read for [`clones`]: whether the picker is up, and the clones to make (with the hero entries'
/// creatures) where it is up, none made yet and the level's root there.
struct CloneFrame {
    up: bool,
    made: Option<(Vec<u32>, Vec<CloneLook>)>,
}

/// The clones' looks, read over the rules where the picker opened and they are not yet made: the entries the opening built,
/// sorted onto the stage's marks, and each source's looks. [`clones`] makes them.
fn clone_looks(
    tree: Res<SharedTree>,
    world: &World,
    install: Res<Install>,
    stage: Res<PickerStage>,
    root: Query<Entity, With<LevelRoot>>,
    sources: Query<(), (Without<PickerClone>, With<Children>)>,
    objects: crate::scripting::ObjectDrawings,
) -> CloneFrame {
    let up = tree.0.lock().unwrap().picker.is_some();
    if !up || stage.made || root.single().is_err() {
        return CloneFrame { up, made: None };
    }
    let world = rules::rules(world);
    // The entries the opening built (`BuildEntries` 0x0076C170, core's `build_entries`): one for each creature of the pool but
    // a summoned one, the leader's marked the hero's (+0x10); the camera (0x007672C0) is placed from that entry's clone.
    let built = {
        let t = tree.0.lock().unwrap();
        t.picker.as_ref().unwrap().entries.clone()
    };
    let heroes: Vec<u32> = built.iter().filter(|e| e.hero).map(|e| e.creature).collect();
    // Each entry's key, tag and stature, and the stage's marks (its waypoints: tag, place, the loaded quaternion's y axis), for
    // core's `sort_and_place_entries` (0x0076AE90) over the lists `StageMarks::gather` (0x0076CC90) files.
    use paragon_core::gui::panels::party::{
        StageEntry, StageMark, StageMarks, create_stage_clone, sort_and_place_entries,
    };
    let mut entries: Vec<StageEntry> = built
        .iter()
        .map(|entry| StageEntry {
            creature: entry.creature,
            key: entry.key,
            tag: world
                .get(entry.creature)
                .filter(|o| o.kind == paragon_core::world::state::object::ObjectType::Creature)
                .map_or_else(String::new, |o| o.tag.clone()),
            stature: i64::from(entry.stature),
        })
        .collect();
    let area = crate::world::area::Area::read(&install.0, "char_stage").ok();
    let marks = StageMarks::gather(area.iter().flat_map(|a| a.waypoints.iter()).map(|m| StageMark {
        tag: m.tag.clone(),
        place: m.at.core(),
        facing: m.turn.core().y_axis(),
    }));
    let placed = sort_and_place_entries(&mut entries, &marks);
    let mut looks = Vec::new();
    for (entry, (at, forward)) in entries.iter().zip(placed) {
        let id = entry.creature;
        let Some(object) = world.get(id) else { continue };
        let tag = object.tag.to_ascii_lowercase();
        // The entry's clone takes the mark's place and its orientation vector as it is (`SetPosition` and
        // `CCObject::SetOrientation` at 0x0076B3A0); the model turns by its yaw alone (0x00A5CBE0) and the camera (0x007672C0)
        // reads the hero's vector.
        let (at, forward) = (at.glam(), forward.glam());
        let yaw = f32::atan2(-forward.x, forward.y);
        // The source's looks (the hero's own head for the hero: the load runs with the source's player byte, 0x007663DA)
        // and its visual effects where it has a model (0x007664B7).
        let (file, mut look) = crate::ui::portrait::sitter_look(&install.0, world, id, None);
        let held: Option<Vec<i64>> = objects.entity(id).is_some_and(|e| sources.contains(e)).then(|| {
            paragon_core::game::effects::held_pictures(world, id)
                .into_iter()
                .map(|(_, row)| row)
                .collect()
        });
        let worn = look
            .as_mut()
            .map(|l| std::mem::take(&mut l.equipment))
            .unwrap_or_default();
        let made = create_stage_clone(
            worn,
            |item: &daolib_sys::LookItem| item.slot,
            held.as_deref(),
            |row| install.0.effect_row(row).is_ok_and(|r| r.show_in_paper_doll),
            look.as_ref()
                .map_or_else(|| world.model_state(id).map_or(0, |m| m.appearance), |l| l.appearance),
        );
        if let Some(look) = look.as_mut() {
            look.equipment = made.wears;
        }
        looks.push(CloneLook {
            id,
            tag,
            at,
            forward,
            yaw,
            file,
            look,
            effects: made.effects,
        });
    }
    CloneFrame {
        up,
        made: Some((heroes, looks)),
    }
}

/// The clones made when the picker opens (one for each entry `BuildEntries` 0x0076C170 made: the pool's creatures but a
/// summoned one, with a row of the table or not) and destroyed when it closes (Leave, 0x0076BEC0). Each is `GameModePartyPicker::CreateStageClone`'s (0x007662A0, core's
/// `create_stage_clone`): a figure of its own drawn from the source's looks without its helmet (a posed
/// [`crate::world::level::Sitter`]: its level 0 alone, its look-at enabled), wearing the source's paperdoll effects where
/// the source is drawn ([`clone_looks`] reads them over the rules).
fn clones(
    In(frame): In<CloneFrame>,
    install: Res<Install>,
    mut stage: ResMut<PickerStage>,
    root: Query<Entity, With<LevelRoot>>,
    existing: Query<Entity, With<PickerClone>>,
    mut commands: Commands,
) {
    if !frame.up {
        if stage.made {
            for e in &existing {
                commands.entity(e).despawn();
            }
            stage.made = false;
            stage.hero = None;
            stage.placed = false;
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
        commands.run_system_cached_with(crate::world::level::stage_set::spawn_stage_set, (root, layout, OFFSET));
    }
    let Some((heroes, looks)) = frame.made else {
        return;
    };
    stage.made = true;
    for clone in looks {
        let CloneLook {
            id,
            tag,
            at,
            forward,
            yaw,
            file,
            look,
            effects,
        } = clone;
        // The first hero entry's (0x00767385), in the sorted order.
        if stage.hero.is_none() && heroes.contains(&id) {
            stage.hero = Some((at, forward));
        }
        commands.spawn((
            Name::new(format!("party picker clone {tag}")),
            Transform {
                translation: at + OFFSET,
                rotation: Quat::from_rotation_z(yaw),
                scale: Vec3::ONE,
            },
            Visibility::Inherited,
            PickerClone(id),
            // No probe of the camp's: the stage's lights are `lighting`'s.
            crate::world::level::figures::Sitter {
                file,
                look,
                cube: String::new(),
                drawn: false,
                posed: true,
            },
            crate::render::vfx::PaperEffects(effects),
            ChildOf(root),
        ));
        info!(
            "party picker: stage: {tag} ({id}) at {at:?}, yaw {:.0}",
            yaw.to_degrees()
        );
    }
}

/// A clone's figure is drawn and its materials are its own. Once, when the clone has its meshes.
#[derive(Component)]
struct Revealed;

fn reveal(
    figures: Query<Entity, (With<PickerClone>, Without<Revealed>)>,
    children: Query<&Children>,
    meshes: Query<(), With<Mesh3d>>,
    mut materials: Query<&mut MeshMaterial3d<crate::render::material::character::DaoCharacter>>,
    mut characters: ResMut<Assets<crate::render::material::character::DaoCharacter>>,
    mut static_materials: Query<&mut MeshMaterial3d<crate::render::material::static_mesh::DaoStatic>>,
    mut statics: ResMut<Assets<crate::render::material::static_mesh::DaoStatic>>,
    mut commands: Commands,
) {
    for figure in &figures {
        let parts: Vec<Entity> = children.iter_descendants(figure).collect();
        if !parts.iter().any(|p| meshes.contains(*p)) {
            continue;
        }
        for part in parts {
            // Each its own material (the clones drawn together share theirs): the entry's tint is the clone's alone.
            if let Ok(mut handle) = materials.get_mut(part)
                && let Some(material) = characters.get(&handle.0).cloned()
            {
                handle.0 = characters.add(material);
            }
            // A weapon's static materials too: the entry's tint (`SetTint` 0x00765470) is the clone's, not the source's.
            if let Ok(mut handle) = static_materials.get_mut(part)
                && let Some(material) = statics.get(&handle.0).cloned()
            {
                handle.0 = statics.add(material);
            }
        }
        commands.entity(figure).insert(Revealed);
    }
}

/// An animation row's `TransitionTo` (FUN_005CA6B0, anim_base column 0xFFC372E7), 1 (the pause) where it has none.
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

/// What [`animate`] reads of the rules for a clone not yet posed: its object's tag, the tag its table row is found by
/// (none where the object is no creature, `GetCreatureById` at 0x00767989), and its state on the stage (core's
/// `picker_state`).
struct CloneState {
    tag: String,
    creature_tag: Option<String>,
    state: i32,
}

/// What [`clone_states`] read for [`animate`]: the entries the opening built, the module's picker table, and each clone not
/// yet posed whose object is there, by its figure.
struct CloneStates {
    entries: Vec<paragon_core::gui::panels::party::PickerStageEntry>,
    table: String,
    of: std::collections::HashMap<Entity, CloneState>,
}

/// The rules [`animate`] reads, for each clone not yet posed: none while no picker is up.
fn clone_states(
    world: &World,
    tree: Res<SharedTree>,
    figures: Query<(Entity, &PickerClone), (With<Revealed>, Without<PickerPose>)>,
) -> Option<CloneStates> {
    let (chosen, locked, entries) = {
        let t = tree.0.lock().unwrap();
        let picker = t.picker.as_ref()?;
        (picker.chosen.clone(), picker.locked.clone(), picker.entries.clone())
    };
    let world = rules::rules(world);
    let of = figures
        .iter()
        .filter_map(|(figure, PickerClone(id))| {
            let object = world.get(*id)?;
            let creature = object.kind == paragon_core::world::state::object::ObjectType::Creature;
            Some((
                figure,
                CloneState {
                    tag: object.tag.clone(),
                    creature_tag: creature.then(|| object.tag.clone()),
                    state: paragon_core::game_modes::screens::picker_state(world, &chosen, &locked, *id),
                },
            ))
        })
        .collect();
    Some(CloneStates {
        entries,
        table: world.interface().party_picker_table.clone(),
        of,
    })
}

/// The clones' clips and the opening poses (`SetOpeningPoses` 0x00766AB0, core's `set_opening_poses`): the clips of the row's
/// `pp_<name>.anb` and the creature's own pause, the row core picks played at once (blend -1.0). The rules are read by
/// [`clone_states`].
fn animate(
    In(read): In<Option<CloneStates>>,
    install: Res<Install>,
    figures: Query<
        (
            Entity,
            &PickerClone,
            &crate::world::level::creature_spawn::ClipTree,
            &crate::world::level::creature_spawn::ClipRest,
        ),
        (With<Revealed>, Without<PickerPose>),
    >,
    mut clips: crate::audio::creature_sound::NamedClips,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut commands: Commands,
) {
    let Some(CloneStates { entries, table, of }) = read else {
        return;
    };
    for (figure, PickerClone(id), look, rest) in &figures {
        let Some(object) = of.get(&figure) else { continue };
        // The entry's blend tree (`ApplyAnimationTree` at 0x0076C3FB) and effect row, as `BuildEntries` read them.
        let mut row = entries
            .iter()
            .find(|e| e.creature == *id)
            .map_or_else(Row::default, |e| Row {
                blend_tree: e.blend_tree.clone(),
                vfx: e.vfx,
                ..Row::default()
            });
        // The poses' animations and sounds: `ReadEntryRows` (0x00767830), the creature's tag as it is (none where the id is
        // no creature, `GetCreatureById` at 0x00767989) in the module's table.
        let tag = object.creature_tag.as_deref();
        if let Some(read) = entry_row(&install.0, &table, tag) {
            row.add_animation = read.add_animation;
            row.remove_animation = read.remove_animation;
            row.add_sound = read.add_sound;
            row.remove_sound = read.remove_sound;
        }
        let mut handles = Vec::new();
        let mut rows = Vec::new();
        let mut events8: Vec<Vec<f32>> = Vec::new();
        let mut add = |animation: i32, file: Option<String>| {
            let Some(file) = file else { return };
            let Ok(clip) = paragon_data::animation_clips::read_clip(&install.0, &file) else {
                return;
            };
            let repeat = install
                .0
                .table_number("anim_base.gda", animation, "Type")
                .is_ok_and(|t| t as i32 & 1 != 0);
            // Its crust events are timed from the file itself (`crust_event_times`), not raised by Bevy's player.
            handles.push(crate::creature::anim::figure_clip(
                &mut clips,
                &install.0,
                &file,
                &clip,
                &rest.0,
                rest.1,
                crate::creature::anim::Marks::Left,
            ));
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
        let state = object.state;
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
        // `SetOpeningPoses` (0x00766AB0, core's `set_opening_poses`).
        let data = crate::scripting::install_data::InstallData::new(&install.0, None);
        let opening = paragon_core::game::party::picker_stage::set_opening_poses(
            &data,
            state,
            row.add_animation,
            row.remove_animation,
        );
        pose.play(opening, Blend::Instant);
        info!(
            "party picker: stage: {} state {state}: opens in row {opening} of {:?}, clips {:?}",
            object.tag,
            row.blend_tree,
            rows.iter().map(|r| r.0).collect::<Vec<_>>()
        );
        // The clone's bones are this figure's player's (its draw made them its targets).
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

/// The posed clones' states on the stage (core's `picker_state`), read over the rules for [`poses`]: none while the picker
/// is closing or not up.
fn pose_states(
    world: &World,
    tree: Res<SharedTree>,
    figures: Query<(Entity, &PickerPose)>,
) -> Option<std::collections::HashMap<Entity, i32>> {
    let (chosen, locked) = {
        let t = tree.0.lock().unwrap();
        // A closing picker's update only waits (`GameModePartyPicker::Update` 0x0076C720, core's `runs`): the stage's area is
        // not updated (`CCArea::Update` at 0x0076CC60), so the clones stand in the pose they had.
        if !t.picker_phase.runs() {
            return None;
        }
        let picker = t.picker.as_ref()?;
        (picker.chosen.clone(), picker.locked.clone())
    };
    let world = rules::rules(world);
    Some(
        figures
            .iter()
            .map(|(figure, pose)| {
                let state = paragon_core::game_modes::screens::picker_state(world, &chosen, &locked, pose.id);
                (figure, state)
            })
            .collect(),
    )
}

/// The poses and their changes: an entry that becomes chosen plays its AddAnimation (673) at blend -2.0 and goes on to
/// its TransitionTo (674) as the clip is done (the Done handler, blend 3.0), with AddSound (SS_YES); one that is let go the
/// RemoveAnimation (675, then 676) and RemoveSound (SS_CUSS). The states are [`pose_states`]'s.
fn poses(
    In(states): In<Option<std::collections::HashMap<Entity, i32>>>,
    time: Res<Time<Real>>,
    install: Res<Install>,
    mut sounds: MessageWriter<paragon_core::gui::sound::SoundRequest>,
    mut figures: Query<(Entity, &mut PickerPose, &mut AnimationPlayer)>,
    mut last_sound: Local<f64>,
) {
    let Some(states) = states else {
        return;
    };
    let dt = time.delta_secs();
    let now = time.elapsed_secs_f64();
    for (figure, mut pose, mut player) in &mut figures {
        let Some(&state) = states.get(&figure) else { continue };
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
            sounds.write(paragon_core::gui::sound::SoundRequest::SoundSet {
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
        .filter(|e| e.id == CRUST_EVENT && paragon_core::scripting::strings::wcstol(&e.text) != 0)
        .map(|e| e.time as f32)
        .collect()
}

/// The crust effects of the clones (`PartyPickerEntry::PlaceEffect` and `EndEffect`): Morrigan's and Wynne's rows (VFX 3042 and
/// 3043) place their crust effect on the clone while it is picked or locked, held unstarted until the pose's event 8
/// starts it at its cast; a clone let go has it removed by the next event 8. Its hooks are the clone's own (a crust row draws on an owner
/// with hooks only, as `start_effects` has it).
fn crust(
    mut commands: Commands,
    tree: Res<SharedTree>,
    rules: rules::Rules,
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
    // The entries are updated only while the picker is open (the loop at 0x0076CB70 is the update's run, core's `runs`).
    if !tree.0.lock().unwrap().picker_phase.runs() {
        return;
    }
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
            let appearance = rules.model_state(pose.id).map_or(0, |o| o.appearance);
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
                    // Placed held (`StageEntry::PlaceEffect` 0x00765F90, held mode 1); not crust-bound, it follows the
                    // clone.
                    effect.life = crate::render::vfx::playing::life_of(&effect.asset, true);
                    effect.follows = (!crate::render::vfx::remote::crust_attached(&effect.asset))
                        .then_some(effect.asset.row.fixed_orientation);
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

/// The stage's lights on the figures' character materials: the three figure lights of the stage level's `_lc` layout
/// (oth999d_0_lc, affect domain 1: char_001 to char_003) and its layout's ambient, as the engine's light list gives a
/// figure in that area. The rest (no sun in a room level; the probe near black) is as `gui_portrait::light` leaves it.
/// And the entry's tint (core's `refresh_tint`, `PartyPickerEntry::RefreshTint` 0x00765830, and its twin 0x00765950, to `SetTint` 0x00765470: the model's `SetTintColor` 0x00A5D730 and
/// `SetColorAlpha` 0x00A5D780, `Object::SetTintColor` 0x00546920 and `SetTintAlpha` 0x00546970, `ApplyTintColor` 0x005452C0, each
/// mesh node's `ObjectNodeMesh::SetTintColor` 0x0055A970): the material's mml_vTintColor, which the character shaders divide the
/// colour by (rgb) and fade (alpha). The tint reaches the wielded models too (core's `set_tint`): a weapon's static
/// materials take it as the body's character materials do.
fn lighting(
    sets: Query<&crate::world::level::stage_set::StageSet>,
    figures: Query<(Entity, Option<&PickerPose>), With<PickerClone>>,
    children: Query<&Children>,
    materials: Query<&MeshMaterial3d<crate::render::material::character::DaoCharacter>>,
    mut characters: ResMut<Assets<crate::render::material::character::DaoCharacter>>,
    static_materials: Query<&MeshMaterial3d<crate::render::material::static_mesh::DaoStatic>>,
    mut statics: ResMut<Assets<crate::render::material::static_mesh::DaoStatic>>,
) {
    use paragon_core::game::party::picker_entry::refresh_tint;
    use paragon_core::rendering::scene_object::ObjectTint;
    let tinted = |held: Vec4, state: i32| {
        let mut tint = ObjectTint {
            rgb: held.truncate().to_array(),
            alpha: held.w,
        };
        let mut applied = refresh_tint(&mut tint, state);
        paragon_core::physics::object_node::set_tint_color(&mut applied);
        Vec4::from_array(applied)
    };
    let Ok(set) = sets.single() else { return };
    let mut lights = [(Vec3::ZERO, 0.0, Vec3::ZERO); 3];
    for (slot, light) in lights.iter_mut().zip(&set.fills) {
        *slot = *light;
    }
    for (figure, pose) in &figures {
        // A figure without its pose yet is no entry in state 3: untinted, as an empty seat's state 0 gives.
        let state = pose.map_or(0, |p| p.state);
        for part in children.iter_descendants(figure) {
            if let Ok(handle) = materials.get(part)
                && let Some(mut material) = characters.get_mut(&handle.0)
            {
                crate::ui::portrait::light(&mut material.params, &lights);
                material.params.ambient = set.ambient.extend(material.params.ambient.w);
                material.params.tint = tinted(material.params.tint, state);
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
            if let Ok(handle) = static_materials.get(part)
                && let Some(held) = statics.get(&handle.0).map(|m| m.params.tint)
            {
                let tint = tinted(held, state);
                if tint != held
                    && let Some(mut material) = statics.get_mut(&handle.0)
                {
                    material.params.tint = tint;
                }
            }
        }
    }
}

/// The clones' look-at, toward the stage's camera: `GameModePartyPicker::CreateStageClone` (0x007662A0) enables each
/// clone's and puts the mode's look target in its slot 2 (core's `stage_clone_look_slots`), the object the mode's update
/// keeps at its rig's place (0x0076CC08), and each entry's update runs it (`PartyPickerEntry::Update` 0x00765880,
/// `UpdateLookAt`) on the mode's clock, the real one. The clone's eyes are its model's hooks as last drawn.
///
/// In the mode's update (`GameModePartyPicker::Update` 0x0076C720, the frame's `ModeUpdateSet`): after the world pass and
/// before the interface's update (`UpdateGUI`), so its draws of the world's streams (the look-at's own 0x00C35780 and the
/// shared 0x00C31994, `LookAt::Update` 0x006CAD80) come where the exe's do. Its parts' pose is drawn on the bones after the
/// animation ([`pose_looks`]).
fn look(
    time: Res<Time<Real>>,
    stage: Res<PickerStage>,
    tree: Res<SharedTree>,
    game: Res<crate::camera::GameCamera>,
    mut random: ResMut<paragon_core::random::Randoms>,
    clones: Query<(), With<PickerClone>>,
    roots: Query<&GlobalTransform, With<LevelRoot>>,
    children: Query<&Children>,
    hooks: Query<(&crate::creature::model_parts::CrustHook, &GlobalTransform)>,
    mut figures: Query<(&crate::creature::figure::FigureOf, &mut crate::creature::lookat::LookAt)>,
    places: Query<&Transform, Without<crate::creature::lookat::LookAt>>,
) {
    if !stage.placed {
        return;
    }
    let target = {
        let t = tree.0.lock().unwrap();
        // The entries' update and the look target's move are the update's run (0x0076CB70, 0x0076CC08; core's `runs`).
        if !t.picker_phase.runs() {
            return;
        }
        if t.picker.is_none() {
            return;
        }
        let [x, y, z, _] = game.rig.place;
        Vec3::new(x, y, z)
    };
    let Ok(root) = roots.single() else { return };
    let to_level = root.affine().inverse();
    let slots = paragon_core::gui::panels::party::stage_clone_look_slots(Some(target.core()));
    let dt = time.delta_secs();
    let random: &mut paragon_core::random::Randoms = &mut random;
    for (of, mut look) in &mut figures {
        if !clones.contains(of.0) {
            continue;
        }
        let Ok(at) = places.get(of.0).copied() else { continue };
        let pose = paragon_core::animation::look_at::ModelPose {
            hooks: children
                .iter_descendants(of.0)
                .filter_map(|part| hooks.get(part).ok())
                .map(|(hook, global)| {
                    let (_, turn, _) = (to_level * global.affine()).to_scale_rotation_translation();
                    let place = to_level.transform_point3(global.translation());
                    (i32::from(hook.0), place.core(), turn.core())
                })
                .collect(),
            turn: at.rotation.core(),
        };
        look.update_by_owner(&at, Some(&pose), slots, dt, random);
    }
}

/// The clones' look-at parts drawn on their bones over the pose the animation wrote, in the frames [`look`] updated them.
fn pose_looks(
    clones: Query<(), With<PickerClone>>,
    mut figures: Query<(&crate::creature::figure::FigureOf, &mut crate::creature::lookat::LookAt)>,
    mut bones: Query<&mut Transform, Without<crate::creature::lookat::LookAt>>,
) {
    for (of, mut look) in &mut figures {
        if clones.contains(of.0) {
            look.write_by_owner(&mut bones);
        }
    }
}

/// The camera over the stage while the picker is up, on the game's one rig (the mode's +0x58 is the game-mode controller's;
/// the scene's camera gives back what it found at the leave, camera/rig.rs): placed on the stage at once, once per opening,
/// the movie's pans made on it (core's `StagePan`), and the rig updated by the open picker's update alone
/// (`GameModePartyPicker::Update` 0x0076C720 replaces `GameMode::Update` and calls `UpdateCamera` in its running phase, at
/// 0x0076CBF7; explore.rs leaves the mode's rig to it).
fn camera(
    time: Res<Time<Real>>,
    mut stage: ResMut<PickerStage>,
    tree: Res<SharedTree>,
    window: Query<&Window, With<PrimaryWindow>>,
    driver: Res<crate::camera::CameraDriver>,
    mut game: ResMut<crate::camera::GameCamera>,
) {
    if *driver != crate::camera::CameraDriver::Picker {
        return;
    }
    let Some((p, f)) = stage.hero.filter(|_| stage.made) else {
        return;
    };
    let mut t = tree.0.lock().unwrap();
    let runs = t.picker_phase.runs();
    let Some(picker) = t.picker.as_mut() else {
        return;
    };
    let rig = &mut game.rig;
    if !stage.placed {
        stage.placed = true;
        // `SetStageCamera` (0x007672C0, core's `set_stage_camera`) on the hero's clone where the stage stands: the view's
        // aspect is the window's. Its `ClearBehaviours` drops a pan asked for before the stage stood.
        picker.pans.clear();
        let aspect = window.single().ok().map(|w| w.width() / w.height().max(1.0));
        paragon_core::gui::panels::party::set_stage_camera(rig, ((p + OFFSET).core(), f.core()), aspect);
    }
    // The movie's PanCameraLeft and PanCameraRight (core's `handle_message_pan_camera_left_message` 0x00765990 and its right
    // twin 0x007659E0), in the order they came.
    for pan in picker.pans.drain(..) {
        pan.apply(rig);
    }
    // `CameraRig::Update`: a pan under way, run by the open picker's update alone (slot +0x58 at 0x0076CBF7). The stage's
    // clear left no collision and no orbit, so the rig's blends are its whole update.
    if runs {
        rig.update_blends(time.delta_secs());
    }
    game.wrote_pose();
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::schedule::ScheduleLabel;

    /// Whether the schedule of `label` runs `system`, as the stage's plugin places it.
    fn runs<M>(app: &mut App, label: impl ScheduleLabel, system: impl IntoSystem<(), (), M>) -> bool {
        let wanted = IntoSystem::into_system(system).system_type();
        app.world_mut()
            .try_schedule_scope(label, |world, schedule| {
                if let Err(error) = schedule.initialize(world) {
                    panic!("the schedule does not build: {error}");
                }
                schedule
                    .systems()
                    .is_ok_and(|mut systems| systems.any(|(_, system)| system.system_type() == wanted))
            })
            .unwrap_or(false)
    }

    /// While the party picker's stage is up, the clones' look-at (`PartyPickerEntry::Update` 0x00765880, `UpdateLookAt`)
    /// shall draw the world's random numbers in the mode's update (`GameModePartyPicker::Update` 0x0076C720): in `Update`,
    /// in the frame's `ModeUpdateSet`, after the world pass and before the interface's update (`UpdateGUI`), and in no
    /// other schedule of the frame; its parts' pose shall be drawn on the bones in `PostUpdate`, after the animation, and
    /// draw nothing. A move of the draw changes which number every later draw of the frame takes.
    #[test]
    fn a_figures_look_draws_in_the_modes_update_before_the_interfaces() {
        let mut app = App::new();
        app.add_plugins(PickerStagePlugin);
        assert!(runs(&mut app, Update, look), "drawn in Update");
        assert!(!runs(&mut app, First, look), "not drawn in First");
        assert!(!runs(&mut app, PreUpdate, look), "not drawn in PreUpdate");
        assert!(
            !runs(&mut app, PostUpdate, look),
            "not drawn in PostUpdate, after the interface"
        );
        assert!(!runs(&mut app, Last, look), "not drawn in Last");
        assert!(runs(&mut app, PostUpdate, pose_looks), "posed in PostUpdate");
        assert!(!runs(&mut app, Update, pose_looks), "not posed in Update");
        let world = app.world_mut();
        let mut schedules = world.remove_resource::<bevy::ecs::schedule::Schedules>().unwrap();
        let update = schedules.get_mut(Update).unwrap();
        update.initialize(world).unwrap();
        let look_key = *update
            .graph()
            .systems_in_set(look.into_system_set().intern())
            .unwrap()
            .iter()
            .next()
            .expect("the look is in Update");
        let in_mode = update
            .graph()
            .systems_in_set(crate::frame::ModeUpdateSet.intern())
            .unwrap();
        assert!(in_mode.contains(&look_key), "in the mode's update");
        let in_interface = update
            .graph()
            .systems_in_set(crate::frame::InterfaceUpdateSet.intern())
            .unwrap();
        assert!(!in_interface.contains(&look_key), "not in the interface's update");
        world.insert_resource(schedules);
    }
}
