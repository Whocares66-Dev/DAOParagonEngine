//! Build, spawn, and reveal the stage's independent copies of the party figures.

use super::{OFFSET, PickerClone, PickerStage};
use crate::ui::gui::SharedTree;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::{Install, LevelRoot};
use bevy::prelude::*;
use paragon_core::game::effects::DURATION_INSTANT;
use paragon_core::world::state::{
    effects_holder::Effects,
    object::{Object, ObjectType, model_state::ModelState},
    object_table::Objects,
};

/// A clone [`clone_looks`] made ready from its source for [`clones`] to make: its object, its tag, the mark's place and
/// orientation vector, its yaw, its looks and its paperdoll effects.
struct CloneLook {
    id: u32,
    tag: String,
    at: Vec3,
    forward: Vec3,
    yaw: f32,
    file: String,
    look: Option<paragon_assets::Look>,
    effects: Vec<i64>,
}

/// What [`clone_looks`] read for [`clones`]: whether the picker is up, and the clones to make (with the hero entries'
/// creatures) where it is up, none made yet and the level's root there.
pub(super) struct CloneFrame {
    up: bool,
    made: Option<(Vec<u32>, Vec<CloneLook>)>,
}

/// The clones' looks, read over the rules where the picker opened and they are not yet made: the entries the opening
/// built, sorted onto the stage's marks, and each source's looks. [`clones`] makes them.
pub(super) fn clone_looks(
    tree: Res<SharedTree>,
    world: &World,
    install: Res<Install>,
    stage: Res<PickerStage>,
    root: Query<Entity, With<LevelRoot>>,
    sources: Query<(), (Without<PickerClone>, With<Children>)>,
    drawings: crate::scripting::ObjectDrawings,
    table: Res<Objects>,
    objects: Query<(&Object, Option<&ModelState>, Option<&Effects>)>,
) -> CloneFrame {
    use paragon_core::gui::panels::party::{
        StageEntry, StageMark, StageMarks, create_stage_clone, sort_and_place_entries,
    };

    let tree = tree.lock();
    let Some(picker) = tree.picker.as_ref() else {
        return CloneFrame { up: false, made: None };
    };
    let up = true;
    if stage.made || root.single().is_err() {
        return CloneFrame { up, made: None };
    }
    let world = paragon_core::world::World::from_ecs(world);
    // The entries the opening built (`BuildEntries` 0x0076C170, core's `build_entries`): one for each creature of the
    // pool but a summoned one, the leader's marked the hero's (+0x10); the camera (0x007672C0) is placed from that
    // entry's clone.
    let built = &picker.entries;
    let heroes: Vec<u32> = built.iter().filter(|e| e.hero).map(|e| e.creature).collect();
    // Each entry's key, tag and stature, and the stage's marks (its waypoints: tag, place, the loaded quaternion's y
    // axis), for core's `sort_and_place_entries` (0x0076AE90) over the lists `StageMarks::gather` (0x0076CC90) files.
    let mut entries: Vec<StageEntry> = built
        .iter()
        .map(|entry| StageEntry {
            creature: entry.creature,
            key: entry.key,
            tag: table
                .entity(entry.creature)
                .and_then(|entity| objects.get(entity).ok())
                .filter(|(object, _, _)| object.kind == ObjectType::Creature)
                .map_or_else(String::new, |(object, _, _)| object.tag.clone()),
            stature: i64::from(entry.stature),
        })
        .collect();
    drop(tree);
    let area = crate::world::area::Area::read(&install.0, &world.interface().party_picker_area).ok();
    let marks = StageMarks::gather(area.iter().flat_map(|a| a.waypoints.iter()).map(|m| StageMark {
        tag: m.tag.clone(),
        place: m.at.core(),
        facing: m.turn.core().y_axis(),
    }));
    let placed = sort_and_place_entries(&mut entries, &marks);
    let mut looks = Vec::new();
    for (entry, (at, forward)) in entries.iter().zip(placed) {
        let id = entry.creature;
        let Some((object, model, effects)) = table.entity(id).and_then(|entity| objects.get(entity).ok()) else {
            continue;
        };
        let tag = object.tag.to_ascii_lowercase();
        // The entry's clone takes the mark's place and its orientation vector as it is (`SetPosition` and
        // `CCObject::SetOrientation` at 0x0076B3A0); the model turns by its yaw alone (0x00A5CBE0) and the camera
        // (0x007672C0) reads the hero's vector.
        let (at, forward) = (at.glam(), forward.glam());
        let yaw = f32::atan2(-forward.x, forward.y);
        // The source's looks (the hero's own head for the hero: the load runs with the source's player byte,
        // 0x007663DA) and its visual effects where it has a model (0x007664B7).
        let (file, mut look) = crate::ui::portrait::sitter_look(&install.0, world, id, None);
        let held: Option<Vec<i64>> = drawings.entity(id).is_some_and(|e| sources.contains(e)).then(|| {
            effects
                .into_iter()
                .flat_map(|effects| effects.valid())
                .filter(|effect| effect.duration_type != DURATION_INSTANT)
                .filter_map(|effect| effect.shown_row().map(i64::from))
                .collect()
        });
        let worn = look.as_mut().map_or_default(|l| std::mem::take(&mut l.equipment));
        let made = create_stage_clone(
            worn,
            |item: &paragon_assets::LookItem| item.slot,
            held.as_deref(),
            |row| install.0.effect_row(row).is_ok_and(|r| r.show_in_paper_doll),
            look.as_ref()
                .map_or_else(|| model.map_or(0, |m| m.appearance), |l| l.appearance),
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
/// summoned one, with a row of the table or not) and destroyed when it closes (Leave, 0x0076BEC0). Each is
/// `GameModePartyPicker::CreateStageClone`'s (0x007662A0, core's `create_stage_clone`): a figure of its own drawn from
/// the source's looks without its helmet (a posed [`crate::world::level::Sitter`]: its level 0 alone, its look-at
/// enabled), wearing the source's paperdoll effects where the source is drawn ([`clone_looks`] reads them over the
/// rules).
pub(super) fn clones(
    In(frame): In<CloneFrame>,
    interface: Res<paragon_core::gui::Interface>,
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
    // The stage's own set, the area's level (char_stage's Layout, oth999d): its rooms, models and lamps, drawn once
    // under the root and kept (the engine never unloads the stage).
    if stage.set_for != Some(root) {
        stage.set_for = Some(root);
        let area = crate::world::area::Area::read(&install.0, &interface.party_picker_area).ok();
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
pub(super) struct Revealed;

pub(super) fn reveal(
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
        if !children.iter_descendants(figure).any(|part| meshes.contains(part)) {
            continue;
        }
        for part in children.iter_descendants(figure) {
            // Each its own material (the clones drawn together share theirs): the entry's tint is the clone's alone.
            if let Ok(mut handle) = materials.get_mut(part)
                && let Some(material) = characters.get(&handle.0).cloned()
            {
                handle.0 = characters.add(material);
            }
            // A weapon's static materials too: the entry's tint (`SetTint` 0x00765470) is the clone's, not the
            // source's.
            if let Ok(mut handle) = static_materials.get_mut(part)
                && let Some(material) = statics.get(&handle.0).cloned()
            {
                handle.0 = statics.add(material);
            }
        }
        commands.entity(figure).insert(Revealed);
    }
}
