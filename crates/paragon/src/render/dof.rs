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
//! `cache_frame_parameters`), `FOCAL_PLANE` before a camera has given it.

/// `scene_focalplane` (the distance the scene's second target is saturated to) before the first frame with a camera:
/// the area camera's far plane (`AREA_FAR`), which 0x00455D50 then copies each frame and 0x0045EEE0 hands the effect.
pub const FOCAL_PLANE: f32 = 4000.0;

/// The dialogue's own da_dof, on a conversation's line with no cut: GameModeDialog's constructor (0x0068FA70) copies the
/// one row of conversation_dof_values.gda (table 203) whose FocusDistance is negative (row 8) into its instance, once; each
/// frame it sets the speaker's distance under the key "focus", which da_dof.ffx.xml doesn't name, so the FocusDistance
/// stays the file's 5 (lib-agent-2's reading, 2026-10-20). None where the table has no such row.
pub fn of_dialogue(install: &daolib_sys::Index) -> Option<Vec<(String, f32)>> {
    const TABLE: &str = "conversation_dof_values.gda";
    const COLUMNS: [&str; 7] = [
        "FocalRadius",
        "NearFade",
        "FarFade",
        "WeightBlur",
        "ArtifactBlur",
        "MaxBlur",
        "RenderBlurRadius",
    ];
    let cell = |row: i32, column: &str| {
        install
            .table_cell(TABLE, row, column)
            .ok()
            .and_then(|c| c.number())
            .map(|v| v as f32)
    };
    let row = (0..64).find(|&row| cell(row, "FocusDistance").is_some_and(|f| f < 0.0))?;
    Some(
        COLUMNS
            .iter()
            .filter_map(|&name| Some((name.to_owned(), cell(row, name)?)))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// conversation_dof_values.gda's one row with a negative FocusDistance (row 8), the dialogue's: FocalRadius 8,
    /// WeightBlur 0.5, ArtifactBlur 1.3, NearFade 1, FarFade 20, MaxBlur 1: the engine's values, not clamped (SetValue
    /// 0x0045ED90); FocusDistance not among them.
    #[test]
    fn the_dialogues_own_depth_of_field() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let values = of_dialogue(&install).expect("a row with a negative FocusDistance");
        let get = |name: &str| values.iter().find(|(n, _)| n == name).map(|(_, v)| *v);
        assert_eq!(get("FocusDistance"), None);
        assert_eq!(get("FocalRadius"), Some(8.0));
        assert_eq!(get("WeightBlur"), Some(0.5));
        assert_eq!(get("NearFade"), Some(1.0));
        assert_eq!(get("FarFade"), Some(20.0));
        assert_eq!(get("MaxBlur"), Some(1.0));
    }
}
