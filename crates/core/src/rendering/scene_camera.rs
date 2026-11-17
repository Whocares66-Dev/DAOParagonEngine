//! The renderer's camera, the parts that are rules: the pixel-aspect factor, the clip plane, the shadow split's blend
//! by the game mode, and the environment models' cut-away override.

/// `GraphicsStructures::Object::SetEnvModelCutAwayOverride` 0x00546650 (Object slot 0x148), which a room's model
/// creation (0x0053A510, at 0x0053A737..0x0053A755) calls with false for an EnvModelCutAwayOverride of 1 and true for 2,
/// and not at all for any other. Every node of the Object (its list, +0x5C..+0x60) whose kind (the node's slot 0x1C) is
/// 1, a mesh, has its cut-away byte (+0x1C9, the one the area's cutoff tests, 0x00466F40) set to `over`, whatever the
/// mesh's own MMHMeshCutAway was; a node of any other kind is left as it is. Then the Object's flag bit 8 (+0x258) is set
/// for true and cleared for false (0x005466D9..0x005466EB), the bit by which the cutoff writes the Object's emitters'
/// opacity. `meshes` is the Object's nodes in order, each mesh node's cut-away byte and `None` for a node that is not a
/// mesh; `emitters_cut_away` is the flag's bit.
pub fn set_env_model_cut_away_override(over: bool, meshes: &mut [Option<bool>], emitters_cut_away: &mut bool) {
    for cut_away in meshes.iter_mut().flatten() {
        *cut_away = over;
    }
    *emitters_cut_away = over;
}

/// The part of `CClientExoApp::FrameUpdate` (0x005D7560) at 0x005D7729 to 0x005D776A: the float the frame gives the scene
/// camera after its place, field of view and shake offset (its slot 0x24, `SceneCamera::SetFloat138` 0x005377D0, which
/// passes it to the render camera's slot 0x24, `ICameraInternal::SetFloat138` 0x00465690: the camera's +0x138). In a
/// cutscene or a conversation (`GetGameMode` 0x005D5E70 answering 5 or 4) it is 0. In any other mode, while the rig holds
/// an orbit (`CameraRig::HasOrbit` 0x006C3260), it is 1 less the rig's eased zoom (+0x24, 0 tactical to 1 close:
/// [`Camera::scene`]), which is `orbit_zoom` here. With no orbit the camera is given nothing (`None`) and keeps the float it
/// has. `ShadowMaps::UpdateSplits` (0x00453740) reads it back and moves the sun's maps out as the view zooms out
/// (`shadow_maps::update_splits_widened`).
pub fn frame_update_split_blend(mode: crate::gui::GameMode, orbit_zoom: Option<f32>) -> Option<f32> {
    if matches!(mode, crate::gui::GameMode::Cutscene | crate::gui::GameMode::Dialog) {
        return Some(0.0);
    }
    orbit_zoom.map(|zoom| 1.0 - zoom)
}

/// How far from 1 the pixel-aspect ratio must be to be kept: the double 0.05 at 0x00AF70B0, which `UpdateAspectCorrection`
/// compares the float distance against unrounded (0x0086A6DB); 0.05 as a float is a hair above it.
pub const PIXEL_ASPECT_BAND: f64 = 0.05;

/// `UpdateAspectCorrection` (0x0086A500): the factor for the primary display's registry mode of `display` pixels (w, h)
/// under a back buffer of `back`. 1.0 windowed, with `DisableAspectRatioCorrection` set, or when the ratio's distance from
/// 1 is at most [`PIXEL_ASPECT_BAND`] (kept only when strictly over it, a NaN not). Else (display w / back w) / (display
/// h / back h). A display of no mode (0 pixels, `EnumDisplaySettingsW` failing or lacking its sizes) gives 1.0.
///
/// Not ported: the inverted quotient at 0x0086A5C0. With `DM_DISPLAYORIENTATION` set the exe reads the word at the
/// `DEVMODEW`'s +0x4C (0x0086A5B0), which for a display is the low half of `dmPosition.x`, not `dmDisplayOrientation`
/// (+0x54), and inverts when it is neither 0 nor 2. The mode asked for is the primary display's (a null device name,
/// 0x0086A561), whose desktop position is always (0, 0): the word is 0 and the branch is never taken, however the display
/// is turned.
#[cfg_attr(not(test), allow(dead_code))] // for a stretched fullscreen mode, which Paragon does not offer
pub fn pixel_aspect(display: (u32, u32), back: (u32, u32), fullscreen: bool, disabled: bool) -> f32 {
    if !fullscreen || disabled || display.0 == 0 || display.1 == 0 || back.0 == 0 || back.1 == 0 {
        return 1.0;
    }
    let ratio = (display.0 as f32 / back.0 as f32) / (display.1 as f32 / back.1 as f32);
    if f64::from((1.0 - ratio).abs()) > PIXEL_ASPECT_BAND {
        ratio
    } else {
        1.0
    }
}

/// A plane distance as the camera takes it: a zero is 0.1 (0x00A2635B-0x00A26395).
pub fn plane(d: f32) -> f32 {
    if d == 0.0 { 0.1 } else { d }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `Object::SetEnvModelCutAwayOverride` (0x00546650) with true writes true into every mesh node's cut-away byte
    /// (0x005466CC), the ones that were false and the ones already true.
    #[test]
    fn a_true_override_cuts_every_mesh_away_whatever_it_was() {
        let mut meshes = [Some(false), Some(true), Some(false)];
        let mut flag = false;
        set_env_model_cut_away_override(true, &mut meshes, &mut flag);
        assert_eq!(meshes, [Some(true), Some(true), Some(true)]);
    }

    /// With false it writes false into every mesh node's byte (0x005466CC), a mesh marked MMHMeshCutAway among them.
    #[test]
    fn a_false_override_leaves_no_mesh_cut_away_whatever_it_was() {
        let mut meshes = [Some(true), Some(false), Some(true)];
        let mut flag = true;
        set_env_model_cut_away_override(false, &mut meshes, &mut flag);
        assert_eq!(meshes, [Some(false), Some(false), Some(false)]);
    }

    /// A node whose kind is not 1 is passed over (0x0054669E), for either value, and the mesh nodes about it are
    /// still written.
    #[test]
    fn a_node_that_is_not_a_mesh_is_left_as_it_is() {
        for over in [true, false] {
            let mut nodes = [None, Some(!over), None, Some(over), None];
            let mut flag = false;
            set_env_model_cut_away_override(over, &mut nodes, &mut flag);
            assert_eq!(nodes, [None, Some(over), None, Some(over), None]);
        }
    }

    /// The Object's flag bit 8 is set for true (0x005466DD) and cleared for false (0x005466EB), whatever it was.
    #[test]
    fn the_objects_flag_bit_8_follows_the_override_whatever_it_was() {
        for before in [false, true] {
            let mut meshes = [Some(false)];
            let mut flag = before;
            set_env_model_cut_away_override(true, &mut meshes, &mut flag);
            assert!(flag);
            let mut flag = before;
            set_env_model_cut_away_override(false, &mut meshes, &mut flag);
            assert!(!flag);
        }
    }

    /// An Object with no nodes skips the loop (0x00546671) and still has its flag written.
    #[test]
    fn an_object_with_no_nodes_still_takes_the_flag() {
        let mut flag = false;
        set_env_model_cut_away_override(true, &mut [], &mut flag);
        assert!(flag);
        set_env_model_cut_away_override(false, &mut [], &mut flag);
        assert!(!flag);
    }

    /// `FrameUpdate` (0x005D7560): game mode 5 (0x005D7730) and game mode 4 (0x005D773C) both jump to the `FLDZ` at
    /// 0x005D775D, before the orbit is asked for: the camera's float is 0 with an orbit at any zoom and with none.
    #[test]
    fn a_cutscene_or_a_conversation_gives_the_camera_zero() {
        for mode in [crate::gui::GameMode::Cutscene, crate::gui::GameMode::Dialog] {
            for orbit_zoom in [None, Some(0.0), Some(0.25), Some(1.0)] {
                assert_eq!(
                    super::frame_update_split_blend(mode, orbit_zoom),
                    Some(0.0),
                    "{mode:?} {orbit_zoom:?}"
                );
            }
        }
    }

    /// `FrameUpdate` (0x005D774C to 0x005D7751): in every other mode, with an orbit on the rig (`HasOrbit` 0x006C3260), the
    /// float is 1 less the rig's eased zoom (+0x24): 1 at the tactical end, 0 at the close one.
    #[test]
    fn an_orbit_gives_the_camera_one_less_its_zoom() {
        use crate::gui::GameMode::*;
        for mode in [
            Invalid,
            Explore,
            Combat,
            Dead,
            Gui,
            FlyCam,
            Fixed,
            Pregame,
            Loading,
            Movie,
            CharGen,
            PartyPicker,
        ] {
            assert_eq!(super::frame_update_split_blend(mode, Some(0.0)), Some(1.0), "{mode:?}");
            assert_eq!(super::frame_update_split_blend(mode, Some(1.0)), Some(0.0), "{mode:?}");
            assert_eq!(
                super::frame_update_split_blend(mode, Some(0.25)),
                Some(0.75),
                "{mode:?}"
            );
        }
    }

    /// `FrameUpdate` (0x005D774A): outside a cutscene and a conversation, a rig with no orbit jumps over the camera's slot
    /// 0x24, so the camera is given nothing.
    #[test]
    fn no_orbit_gives_the_camera_nothing() {
        use crate::gui::GameMode::*;
        for mode in [
            Invalid,
            Explore,
            Combat,
            Dead,
            Gui,
            FlyCam,
            Fixed,
            Pregame,
            Loading,
            Movie,
            CharGen,
            PartyPicker,
        ] {
            assert_eq!(super::frame_update_split_blend(mode, None), None, "{mode:?}");
        }
    }

    /// 0x0086A548: windowed, the factor is 1.0 however the display would stretch.
    #[test]
    fn a_windowed_game_has_no_pixel_aspect() {
        assert_eq!(pixel_aspect((1920, 1080), (1024, 768), false, false), 1.0);
    }

    /// 0x0086A52B: `DisableAspectRatioCorrection` set, the factor is 1.0 even fullscreen on a stretching display.
    #[test]
    fn disabling_the_correction_gives_no_pixel_aspect() {
        assert_eq!(pixel_aspect((1920, 1080), (1024, 768), true, true), 1.0);
    }

    /// 0x0086A579-0x0086A593: no display mode (the enumeration failing or lacking its sizes) leaves the factor 1.0.
    #[test]
    fn no_display_mode_gives_no_pixel_aspect() {
        assert_eq!(pixel_aspect((0, 0), (1024, 768), true, false), 1.0);
    }

    /// 0x0086A613-0x0086A6BB: fullscreen, (display w / back w) / (display h / back h), in floats. A display taller than
    /// wide is divided the same way: the inverted quotient at 0x0086A5C0 is never taken on the primary display.
    #[test]
    fn the_pixel_aspect_is_the_displays_over_the_back_buffers() {
        let stretched = pixel_aspect((1920, 1080), (1024, 768), true, false);
        assert_eq!(stretched, (1920.0_f32 / 1024.0) / (1080.0_f32 / 768.0));
        assert!((stretched - (16.0 / 9.0) / (4.0 / 3.0)).abs() < 1e-4);
        let upright = pixel_aspect((1080, 1920), (768, 1024), true, false);
        assert_eq!(upright, (1080.0_f32 / 768.0) / (1920.0_f32 / 1024.0));
    }

    /// 0x0086A6E3: a ratio at most [`PIXEL_ASPECT_BAND`] from 1 gives 1.0, on either side of 1 and at the native mode.
    #[test]
    fn a_ratio_within_the_band_gives_no_pixel_aspect() {
        // 1280x1024 (1.25) against 1200x1000 (1.2): 1.0417, within the band.
        assert_eq!(pixel_aspect((1280, 1024), (1200, 1000), true, false), 1.0);
        // 0.96 below 1, within the band too.
        assert_eq!(pixel_aspect((960, 1000), (1000, 1000), true, false), 1.0);
        // The native mode: no stretch.
        assert_eq!(pixel_aspect((1920, 1080), (1920, 1080), true, false), 1.0);
    }

    /// 0x0086A6DB: the band is the double 0.05 (0x00AF70B0), the ratio kept only strictly over it: a ratio of 0.95 as a float
    /// is 0.0500000119 from 1, a hair over, and is kept.
    #[test]
    fn the_band_is_the_double_at_0x00af70b0_kept_only_strictly_over() {
        assert_eq!(PIXEL_ASPECT_BAND, 0.05);
        assert!(f64::from(1.0 - 0.95_f32) > PIXEL_ASPECT_BAND);
        assert_eq!(pixel_aspect((950, 1000), (1000, 1000), true, false), 0.95);
        // 0.951 is under it.
        assert_eq!(pixel_aspect((951, 1000), (1000, 1000), true, false), 1.0);
    }

    /// 0x0086A6C7: ratios on either side of 1 are kept alike once out of the band.
    #[test]
    fn ratios_below_and_above_one_are_both_kept() {
        assert_eq!(pixel_aspect((1000, 1000), (1000, 1250), true, false), 1.25);
        assert_eq!(pixel_aspect((1000, 1250), (1000, 1000), true, false), 0.8);
    }
}
