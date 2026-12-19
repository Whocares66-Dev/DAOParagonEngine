//! The party picker's stage (#243, #152): the 3D scene behind partypicker.gfx, where the game shows one figure for each
//! entry of the picker's pool and picks a follower by a ray through the stage's camera. DAOLib 403427d, dev/PARTY.md
//! "The 3D stage" (lib-agent-2's reading of the GOG exe):
//!
//! - The engine switches the renderer's active scene to the module's SharedCharacterStage (`char_stage`, 0x00707040)
//!   and makes one fresh creature for each entry (0x007662A0), copying the follower's appearance and equipment, in that
//!   scene only. Each stands on the stage mark tagged `char_` + its tag (0x0076AE90: otherwise the next mark of its
//!   Stature's list, `char_short`, `char_med`, `char_tall`; otherwise the origin). Nothing is scaled.
//! - The camera (0x007672C0): field of view 30 degrees, at `P + d F + (-0.5) (F.y, -F.x, 0) + (0, 0, 2.5)` from the
//!   hero's clone (position P, facing F), d 7.75 (7.0 from an aspect of 1.6), looking at `P + (0, 0, 0.75)`.
//!   PanCameraLeft and PanCameraRight (0x00765990, 0x007659E0) slide it 1 m along its right over 1 s.
//! - The pick (0x007675B0): the mouse through that camera, matched to the clones.
//! - Leave (0x0076BEC0) destroys the clones and restores the camera.
//!
//! What is done here, as the first working pass: the camp stays the one area the app has (the area's resources are
//! global), so the stage is a place 3 km from it in the same world, under the level's root, seen by the one camera
//! while the picker is up (the sky follows the camera). The clones are `CreateStageClone`'s (0x007662A0, core's
//! `create_stage_clone`): each a figure of its own drawn from the follower's looks with its helmet off (as the
//! portraits' studio draws its sitter, portrait.rs), its look-at on the stage's camera (`look`), wearing the follower's
//! paperdoll effects; not yet the engine's blend trees; the poses (673 to 676) and the sounds are made; the crust
//! effects are `crust` below; the unavailable tint is `lighting`'s. The stage's own set is drawn: char_stage's layout
//! (oth999d: floor, three arches, the platform glow), its lamps and lightmaps, by level::spawn_stage_set, and its three
//! figure lights light the clones (DAOLib dev/CHARGEN.md, "The stage the camera looks at"). The stage is the current
//! area while the picker is up (0x00707040, `activate`): the frame takes its layout's effects and its grade, and the
//! set and the clones take its atmosphere's fog. The game camera supplies the frame's HDR or vanilla gamma path.
//!
//! The pan: `HandleMessage_PanCameraLeftMessage` (0x00765990) and `PanCameraRightMessage` (0x007659E0) are core's
//! (`panels::party`), kept by the movie's message and made on the game's one rig by `camera`, which places the rig on
//! the stage and runs its blends.

use crate::ui::gui::SharedTree;
use crate::world::level::Install;
use bevy::prelude::*;

mod clones;
mod entries;
mod lighting;
mod pose;
#[cfg(test)]
mod tests;
mod view;

pub(crate) use entries::{build_entries, picker_order};

use clones::{clone_looks, clones, reveal};
use lighting::lighting;
use pose::{animate, clone_states, crust, pose_states, poses};
use view::{camera, look, pose_looks};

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
    /// Camera rig pose and FOV saved on Party Picker entry and restored on leave (`0x0076CF40` / `0x0076BEC0`).
    saved_camera: Option<([f32; 4], paragon_core::math::Quat, f32)>,
    /// The level root the stage's set was asked for under (the set is a child of it and goes with it).
    set_for: Option<Entity>,
    /// The stage area's colour grade: char_stage's row of areadata (by its AREA_ID), none where it has none.
    grade: Option<paragon_data::tables::AreaGrade>,
    /// The area made current before the stage was (`CCArea::ActivateSavingPrevious` 0x00707040 keeps it at the stage's
    /// +0x6E8), made current again at the leave (`RestorePreviousActive` 0x00707020); some while the stage is current.
    previous: Option<Option<String>>,
}

impl PickerStage {
    /// Whether the picker stage has spawned its clones, activated `StageSet` fog/frame effects, and placed its camera.
    pub(crate) fn is_ready(&self) -> bool {
        self.made && self.placed && self.previous.is_some()
    }
}

/// The frame's effects while the picker is up: the stage's list made once and made current, the area played's made
/// current again at the close (`CCArea::ActivateSavingPrevious` 0x00707040: `SetSceneActive(true)` 0x0067C3B0 then
/// `SetFocusObject` 0x0067F5C0 on the stage, which finds its list current and eases nothing; `RestorePreviousActive`
/// 0x00707020: `SetSceneActive(true)` on the area kept). Neither list is made again, so what a script set on the area
/// played is there at the close.
fn activate(
    interface: Res<paragon_core::gui::Interface>,
    tree: Res<SharedTree>,
    sets: Query<&crate::world::level::stage_set::StageSet>,
    install: Res<Install>,
    mut stage: ResMut<PickerStage>,
    mut effects: ResMut<paragon_core::rendering::frame_effects::FrameEffects>,
) {
    let up = tree.lock().picker.is_some();
    if up == stage.previous.is_some() {
        return;
    }
    let effects = &mut *effects;
    if up {
        // The set is made a frame after the opening asks for it: the stage is made current once it is there.
        let Ok(set) = sets.single() else { return };
        crate::render::frame::load_area(
            effects,
            &interface.party_picker_area,
            &set.effects,
            stage.grade.as_ref(),
            &install.0,
        );
        stage.previous = Some(effects.current_area().map(str::to_owned));
        effects.set_scene_active(&interface.party_picker_area);
        effects.select_for_focus(&interface.party_picker_area);
    } else if let Some(Some(played)) = stage.previous.take() {
        effects.set_scene_active(&played);
    }
}

pub(crate) fn register(app: &mut App) {
    let picker_active = |tree: Res<SharedTree>, stage: Res<PickerStage>| {
        stage.made || stage.previous.is_some() || stage.saved_camera.is_some() || tree.lock().picker.is_some()
    };
    app.init_resource::<PickerStage>()
        .add_systems(
            Update,
            (
                clone_looks.pipe(clones),
                crate::world::level::figures::draw_sitters
                    .run_if(resource_exists::<Install>)
                    .in_set(crate::frame::WorldLiveSet),
                activate,
                reveal,
                clone_states.pipe(animate),
                pose_states.pipe(poses),
                crust,
                lighting,
            )
                .chain()
                .run_if(picker_active)
                .in_set(crate::frame::InterfacePhase::Views),
        )
        .add_systems(
            PostUpdate,
            camera.run_if(picker_active).in_set(crate::camera::CameraSystems::Write),
        )
        // The entries' update is the mode's (`GameModePartyPicker::Update` 0x0076C720), before the interface's.
        .add_systems(Update, look.run_if(picker_active).in_set(crate::frame::ModeUpdateSet))
        // The parts' pose after the clips are written and before the bones' places are made, as the creatures'
        // look-at is.
        .add_systems(
            PostUpdate,
            pose_looks
                .run_if(picker_active)
                .after(bevy::app::AnimationSystems)
                .after(crate::creature::lookat::look_at)
                .before(crate::creature::face::apply)
                .before(bevy::transform::TransformSystems::Propagate),
        );
}
