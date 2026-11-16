//! da_dof, the game's depth of field, for the vanilla path (#32, #358): the frame effect (frame.rs runs its program, its
//! shaders shaders/dao_dof.wesl) that conversations and cutscenes put in the manager 0x00C1EAC4. So it runs after the
//! area's effects, its layer 5 only among that list's.
//!
//! The scene's distance is the main pass's depth buffer here; the game writes it into a second target (oC1) that its
//! shaders encode, and the effect decodes (dao_dof.wesl says how).
//!
//! Under the game's multisampling (AntialiasingLevel above 0, g_multisampleRequest 0x00C1EB48) the game's distance is not
//! the scene's: Renderer::SelectDepthPath (0x00459230) disables da_depth, so nothing writes the second target in the
//! main pass, and the Depth texture (the preallocated backbuffer 1, GetPreallocatedResource 0x00455AC0) is instead the
//! copy of the colour target that EclipseUmbraCommander::command (0x0045C8E0) takes at the end of Umbra's colour-writing
//! depth pre-pass (case 0xA1, CopyBackBufferToSurface slot 51), cleared to the far colour (0.34464, 0.99609, 0.996084)
//! at its start (case 0xA0). Whether Umbra draws that pre-pass in a frame is Umbra's own and was seen to differ between
//! runs of one save (sharp when it draws, the whole picture far and blurred when it draws nothing), so it is not ported:
//! Paragon's distance is the pre-pass-drawn case, the same as AntialiasingLevel 0 (#419).
//!
//! `scene_focalplane`, what the distance is clamped to, is the scene camera's far plane, copied each frame (0x0045EEE0
//! from 0x00455D50; lib-agent-2's reading, 2026-10-20): `FrameEffects::focal_plane` (frame.rs's
//! `cache_frame_parameters`), before a camera has given it the float the exe's data holds at 0x00BF2200
//! (`paragon_core::rendering::frame_effects::lists::FOCAL_PLANE_AT_START`).

/// The dialogue's own da_dof's values, on a conversation's line with no cut: `GameModeDialog::InitDepthOfField`
/// (0x0068FA70, `paragon_core::rendering::frame_effects::lists::init_depth_of_field`) over the install's merged tables 203 and 204
/// (conversation_dof_values, conversation_dof_parameters), each walked by row index, a place in its rows sorted by ID,
/// read once. Each frame the exe sets the speaker's distance under the key "focus", which da_dof.ffx.xml doesn't name,
/// so the FocusDistance stays the file's 5 (lib-agent-2's reading, 2026-10-20).
pub fn of_dialogue(install: &daolib_sys::Index) -> Vec<(String, f32)> {
    use paragon_core::rendering::frame_effects::lists::{
        DOF_PARAMETER, DOF_PARAMETERS_TABLE, DOF_VALUES_TABLE, init_depth_of_field,
    };
    let rows = install.worksheet_rows(DOF_VALUES_TABLE).unwrap_or_default();
    let value = |row: usize, column: &str| {
        install
            .worksheet_cell(DOF_VALUES_TABLE, rows[row], column)
            .ok()
            .and_then(|c| c.number())
            .map(|v| v as f32)
    };
    let parameters = install
        .worksheet_rows(DOF_PARAMETERS_TABLE)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|id| {
            install
                .worksheet_cell(DOF_PARAMETERS_TABLE, id, DOF_PARAMETER)
                .ok()?
                .text()
                .map(str::to_owned)
        });
    init_depth_of_field(rows.len(), value, parameters)
}
