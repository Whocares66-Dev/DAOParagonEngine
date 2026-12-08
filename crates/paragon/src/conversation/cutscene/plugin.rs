use super::{CutsceneSound, Cutscenes};
use crate::conversation::cutscene::actor_drives::{drive_cloth_physics, drive_gore, drive_links, drive_weapons};
use crate::conversation::cutscene::frame_update::{settle, skip, update};
use crate::conversation::cutscene::line_following::{follow_dialogue, hold_replies};
use crate::conversation::cutscene::loading::{load, prepare};
use crate::conversation::cutscene::picture::{
    drive_camera, drive_frame_effects, drive_render_state, set_fog_override, setup_subtitle, show_subtitle,
    subtitle_text,
};
use bevy::prelude::*;

pub struct CutscenePlugin;

impl Plugin for CutscenePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Cutscenes>()
            .add_message::<CutsceneSound>()
            .add_message::<crate::render::vfx::PlaceTeleport>()
            .add_systems(Startup, setup_subtitle)
            .add_systems(
                Update,
                (
                    load,
                    follow_dialogue,
                    // What a bind does to the bodies, in the frame the creature is bound (`BindLookAt` 0x007F2460).
                    crate::scripting::performer::combat_moves::bound_to_cut,
                    drive_render_state,
                    prepare,
                    skip,
                    update,
                    drive_links,
                    drive_weapons,
                    drive_gore,
                    drive_cloth_physics,
                    hold_replies,
                    subtitle_text.pipe(show_subtitle),
                    set_fog_override,
                )
                    .chain()
                    // The cutscene mode's update follows `World_Update` (`GameModeController::Update` 0x00641F90 runs
                    // the mode's update at 0x00641FEA, after the world's frame): the cut takes the world's random
                    // streams after the pass has drawn from them.
                    .after(crate::frame::WorldPassSet)
                    .before(crate::conversation::dialogue::DialogueUpdate),
            )
            // A release plays its clip inside `ReleaseLookAt` (0x007F2800), in the call that makes it, and
            // `GameModeController::Update` (0x00641F90) makes them in three places: `SwitchMode` (the dialogue's
            // `Leave` and `Enter`, 0x006910D0, 0x0068FE40) first, `World_Update`'s commands (a script's participant
            // removed), then the mode's own update (`ShowLine`, an abort, the end: 0x0068DDD0). So the clips are played
            // at the end of each of the three places, the first before the client pass.
            .add_systems(
                Update,
                (
                    settle.after(crate::scripting::world_pass::world_frame).before(load),
                    settle.after(crate::conversation::dialogue::DialogueSystems),
                ),
            )
            .add_systems(
                crate::scripting::world_pass::FrameSwitched,
                settle.after(crate::conversation::dialogue::DialogueEntry),
            )
            .add_systems(
                PostUpdate,
                (
                    drive_camera.in_set(crate::camera::CameraSystems::Write),
                    drive_frame_effects,
                ),
            );
    }
}
