//! The renderer's camera, the parts that are rules: the pixel-aspect factor, the clip plane, the shadow split's blend
//! by the game mode, and the environment models' cut-away override.

/// `GraphicsStructures::Object::SetEnvModelCutAwayOverride` 0x00546650 (Object slot 0x148), which a room's model
/// creation (0x0053A510, at 0x0053A737..0x0053A755) calls with false for an EnvModelCutAwayOverride of 1 and true for
/// 2, and not at all for any other. Every node of the Object (its list, +0x5C..+0x60) whose kind (the node's slot 0x1C)
/// is 1, a mesh, has its cut-away byte (+0x1C9, the one the area's cutoff tests, 0x00466F40) set to `over`, whatever
/// the mesh's own MMHMeshCutAway was; a node of any other kind is left as it is. Then the Object's flag bit 8 (+0x258)
/// is set for true and cleared for false (0x005466D9..0x005466EB), the bit by which the cutoff writes the Object's
/// emitters' opacity. `meshes` is the Object's nodes in order, each mesh node's cut-away byte and `None` for a node
/// that is not a mesh; `emitters_cut_away` is the flag's bit.
pub fn set_env_model_cut_away_override(over: bool, meshes: &mut [Option<bool>], emitters_cut_away: &mut bool) {
    for cut_away in meshes.iter_mut().flatten() {
        *cut_away = over;
    }
    *emitters_cut_away = over;
}

/// The part of `CClientExoApp::FrameUpdate` (0x005D7560) at 0x005D7729 to 0x005D776A: the float the frame gives the
/// scene camera after its place, field of view and shake offset (its slot 0x24, `SceneCamera::SetFloat138` 0x005377D0,
/// which passes it to the render camera's slot 0x24, `ICameraInternal::SetFloat138` 0x00465690: the camera's +0x138).
/// In a cutscene or a conversation (`GetGameMode` 0x005D5E70 answering 5 or 4) it is 0. In any other mode, while the
/// rig holds an orbit (`CameraRig::HasOrbit` 0x006C3260), it is 1 less the rig's eased zoom (+0x24, 0 tactical to 1
/// close: `Camera::scene`), which is `orbit_zoom` here. With no orbit the camera is given nothing (`None`) and keeps
/// the float it has. `ShadowMaps::UpdateSplits` (0x00453740) reads it back and moves the sun's maps out as the view
/// zooms out (`shadow_maps::update_splits_widened`).
pub fn frame_update_split_blend(mode: paragon_types::GameMode, orbit_zoom: Option<f32>) -> Option<f32> {
    if matches!(
        mode,
        paragon_types::GameMode::Cutscene | paragon_types::GameMode::Dialog
    ) {
        return Some(0.0);
    }
    orbit_zoom.map(|zoom| 1.0 - zoom)
}

/// How far from 1 the pixel-aspect ratio must be to be kept: the double 0.05 at 0x00AF70B0, which
/// `UpdateAspectCorrection` compares the float distance against unrounded (0x0086A6DB); 0.05 as a float is a hair above
/// it, so the nearest float is the first distance to keep.
pub const PIXEL_ASPECT_BAND: f32 = 0.05;

/// `UpdateAspectCorrection` (0x0086A500): the pixel-aspect correction factor for the primary display's desktop mode
/// `display` under a back buffer of `back`.
///
/// INTENTIONAL IMPROVEMENT OVER VANILLA (documented in `docs/DIFFERENCES.md` — do not revert for vanilla parity,
/// #626): vanilla DAO computed `(display.0 / back.0) / (display.1 / back.1)` in exclusive full screen whenever
/// `DisableAspectRatioCorrection` was `0` and the ratio differed from `1.0` by at least [`PIXEL_ASPECT_BAND`] (0.05),
/// assuming legacy monitors stretched non-native full-screen modes across the whole panel. Modern GPUs and displays
/// preserve square pixels (pillarboxing or letterboxing non-native modes), so vanilla's pre-distortion squishes the
/// 3D scene while leaving the UI untouched (for example, rendering a 32:9 3D projection inside a 16:9 `3840x2160`
/// full-screen frame on a `7680x2160` ultrawide desktop, even when an existing vanilla `DragonAge.ini` has
/// `DisableAspectRatioCorrection=0`). Always return `1.0` so the 3D scene camera matches the back buffer's true
/// square-pixel aspect ratio.
pub fn pixel_aspect(_display: (u32, u32), _back: (u32, u32), _fullscreen: bool, _disabled: bool) -> f32 {
    1.0
}

/// A plane distance as the camera takes it: a zero is 0.1 (0x00A2635B-0x00A26395).
pub fn plane(d: f32) -> f32 {
    if d == 0.0 { 0.1 } else { d }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `Object::SetEnvModelCutAwayOverride` (0x00546650): (the override, the nodes before, the flag before, the nodes
    /// after), each row under its rule.
    #[test]
    fn set_env_model_cut_away_override_0x00546650_writes_every_mesh_and_the_flag() {
        let rows: &[(bool, &[Option<bool>], bool, &[Option<bool>])] = &[
            // a_true_override_cuts_every_mesh_away_whatever_it_was: true is written into every mesh node's cut-away
            // byte (0x005466CC), the ones that were false and the ones already true.
            (true, &[Some(false), Some(true), Some(false)], false, &[Some(true); 3]),
            // a_false_override_leaves_no_mesh_cut_away_whatever_it_was: false is written into every mesh node's byte
            // (0x005466CC), a mesh marked MMHMeshCutAway among them.
            (false, &[Some(true), Some(false), Some(true)], true, &[Some(false); 3]),
            // a_node_that_is_not_a_mesh_is_left_as_it_is: a node whose kind is not 1 is passed over (0x0054669E), for
            // either value, and the mesh nodes about it are still written.
            (
                true,
                &[None, Some(false), None, Some(true), None],
                false,
                &[None, Some(true), None, Some(true), None],
            ),
            (
                false,
                &[None, Some(true), None, Some(false), None],
                false,
                &[None, Some(false), None, Some(false), None],
            ),
            // the_objects_flag_bit_8_follows_the_override_whatever_it_was: the Object's flag bit 8 is set for true
            // (0x005466DD) and cleared for false (0x005466EB), whatever it was.
            (true, &[Some(false)], false, &[Some(true)]),
            (true, &[Some(false)], true, &[Some(true)]),
            (false, &[Some(false)], false, &[Some(false)]),
            (false, &[Some(false)], true, &[Some(false)]),
            // an_object_with_no_nodes_still_takes_the_flag: an Object with no nodes skips the loop (0x00546671) and
            // still has its flag written.
            (true, &[], false, &[]),
            (false, &[], true, &[]),
        ];
        for &(over, before, flag_before, after) in rows {
            let mut nodes = before.to_vec();
            let mut flag = flag_before;
            set_env_model_cut_away_override(over, &mut nodes, &mut flag);
            assert_eq!(nodes, after, "{over} over {before:?}");
            assert_eq!(flag, over, "{over} over {before:?}, the flag {flag_before}");
        }
    }

    /// Intentional improvement over vanilla `UpdateAspectCorrection` (`0x0086A500`, #626): always returns `1.0`
    /// (square pixels) even in exclusive full screen on an ultrawide desktop with `DisableAspectRatioCorrection=0`.
    #[test]
    fn update_aspect_correction_0x0086a500() {
        for (display, back, fullscreen, disabled) in [
            ((1920, 1080), (1024, 768), false, false),
            ((1920, 1080), (1024, 768), true, true),
            ((1920, 1080), (1024, 768), true, false),
            ((7680, 2160), (3840, 2160), true, false),
            ((5120, 1440), (2560, 1440), true, false),
            ((3440, 1440), (2560, 1440), true, false),
            ((0, 0), (1024, 768), true, false),
            ((1080, 1920), (768, 1024), true, false),
            ((1920, 1080), (1920, 1080), true, false),
            ((950, 1000), (1000, 1000), true, false),
            ((1000, 1000), (1000, 1250), true, false),
        ] {
            assert_eq!(
                pixel_aspect(display, back, fullscreen, disabled),
                1.0,
                "{display:?} on {back:?} (fullscreen={fullscreen}, disabled={disabled})"
            );
        }
        assert_eq!(PIXEL_ASPECT_BAND, 0.05);
    }
}
