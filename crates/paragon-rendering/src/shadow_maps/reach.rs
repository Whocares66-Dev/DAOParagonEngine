//! Shadow map far reach, cutscene shadow range overrides, and split slice calculation
//! (`Renderer::ShadowMaps::Update` 0x00453900, `UpdateSplits` 0x00453740, `ResetMatrices` 0x00452CB0).

use super::maps::CREATED_REACHES;

/// The shadow range override global (`g_shadowRangeOverrideSq`, 0x00BF2094) as the exe's image has it before any cut:
/// -1.0 (the dword 0xBF800000 there), so `ResetMatrices` (0x00452CD0, its `0.0 <` test) leaves the reaches alone.
pub const RANGE_OVERRIDE_UNSET: f32 = -1.0;

/// The far reach squared (`_s_farReachSquared`, 0x00BF20B4) as the exe's image has it: 900.0 (the dword 0x44610000
/// there), the square of the far reach [`CREATED_REACHES`] gives.
pub const FAR_REACH_SQUARED_CREATED: f32 = CREATED_REACHES.1 * CREATED_REACHES.1;

/// The two globals a cutscene's shadow range and the maps' far reach go through: the override (0x00BF2094) a cut's load
/// sets and its teardown puts back, and the far reach squared (0x00BF20B4) `UpdateSplits` reads and `ResetMatrices` and
/// `SetDetailLevel` write.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowReach {
    range_override_squared: f32,
    far_reach_squared: f32,
    /// Bit 4 of `s_flags` (0x00C1E7E4): the maps were updated for a frame since they were last off. `Create`
    /// (0x00455580) sets it as it makes the maps (`OR 5` at 0x00455655), `Update` (0x00453900) on each frame it runs
    /// (0x00453945) and clears it at the first frame the maps are off (0x00453A99). At level 0 `Create` makes no maps
    /// and leaves it clear (`OR 1` at 0x004556AD); it starts set here all the same, because the maps are then off and
    /// the first frame, which no cut's override comes before, clears it with nothing to take.
    drawn: bool,
}

impl Default for ShadowReach {
    fn default() -> Self {
        Self {
            range_override_squared: RANGE_OVERRIDE_UNSET,
            far_reach_squared: FAR_REACH_SQUARED_CREATED,
            drawn: true,
        }
    }
}

impl ShadowReach {
    /// Part of `CutscenePlayer::Load` (0x007E1910): the override as it stands is kept for the player (0x007E2151,
    /// stored to +0x24 at 0x007E215C, returned here), and a file range (`CutsceneShadowRadius`, field 5020, 0x139C,
    /// read at 0x007E2184) above 0 (the compare at 0x007E2193, jumping over the store at 0x007E219C when not) is
    /// squared into the override (0x007E219E, 0x007E21A0).
    pub fn begin_cut(&mut self, file_range: f32) -> f32 {
        let kept = self.range_override_squared;
        if 0.0 < file_range {
            self.range_override_squared = file_range * file_range;
        }
        kept
    }

    /// Part of the cut player's teardown (`CutscenePlayer::Teardown` 0x007E10A0): the override the player kept (+0x24)
    /// is stored back into the global (`FSTP float ptr [0x00bf2094]` at 0x007E17D1).
    pub fn end_cut(&mut self, kept: f32) {
        self.range_override_squared = kept;
    }

    /// `Renderer::ShadowMaps::ResetMatrices` (0x00452CB0), the far reach's part: an override above 0 (0x00452CE0, the
    /// compare at 0x00452CEA) is stored as the far reach squared (0x00452D1A).
    fn reset_matrices(&mut self) {
        if 0.0 < self.range_override_squared {
            self.far_reach_squared = self.range_override_squared;
        }
    }

    /// Part of `Renderer::ShadowMaps::SetDetailLevel` (0x004556E0), for a level changed while the game runs: the
    /// level's far reach is stored squared (0x00455792), then `ResetMatrices` (0x004556E0's call at its end).
    pub fn set_detail_far(&mut self, far: f32) {
        self.far_reach_squared = far * far;
        self.reset_matrices();
    }

    /// `Renderer::ShadowMaps::Update` (0x00453900) for a frame, `near` the maps' near reach, `blend` the camera's float
    /// +0x138 and `camera` its near and far clips (`SetCamera` 0x00452960). With the maps on (bit 2 of `s_flags`, the
    /// test at 0x0045393D) it sets the drawn bit (0x00453945), then `UpdateSplits` (0x00453740: the square root of the
    /// far reach squared at 0x00453761, widened by [`update_splits_widened`] and cut into [`update_splits_slices`])
    /// answers the two maps' slices of the view, and `ResetMatrices` (0x00453A45) takes the override into the far reach
    /// squared after them, so an override shows from the next frame. With them off it answers none. The first such
    /// frame after drawn ones runs `ResetMatrices` (0x00453A94) and clears the drawn bit (0x00453A99), so a cut's
    /// override is taken into the far reach then. Later frames that are off do nothing (the test at 0x00453A90).
    ///
    /// Left, as play does not reach them: the `SetEnabled(1)` on bit 0x10 (0x0045390E, a bit nothing sets), the frame
    /// with no camera or no maps made (0x0045392D: `EndFrame` 0x00528BB0 calls it on a started renderer, whose `Create`
    /// has set bit 1) and the SpeedTree light override (0x004539C3, a switch nothing writes). The frame stamp
    /// (0x00453948), the sun's way (0x00453997 to 0x00453A37) and the blur width (0x00453A60) are the app's:
    /// render/shadow.rs.
    pub fn update_frame(
        &mut self,
        near: f32,
        enabled: bool,
        blend: f32,
        camera: (f32, f32),
    ) -> Option<[(f32, f32); 2]> {
        if enabled {
            self.drawn = true;
            let (near, far) = update_splits_widened(near, self.far_reach_squared.sqrt(), blend);
            self.reset_matrices();
            return Some(update_splits_slices(camera.0, camera.1, near, far));
        }
        if self.drawn {
            self.reset_matrices();
            self.drawn = false;
        }
        None
    }
}

/// The camera's blend above which `UpdateSplits` moves the maps out: the double 0.4 at 0x00AE7128, which the camera's
/// float is compared with at 0x0045377C (`FCOM double ptr`). It is a double: the float nearest 0.4 is a little above
/// it, and so widens.
pub const SPLIT_BLEND_FROM: f64 = 0.4;

/// The reach the near map's far end goes toward as the camera's blend goes to 1 (`s_splitBlendReach`, the float 20.0 at
/// 0x00BF20D0, loaded at 0x00453789).
pub const SPLIT_BLEND_REACH: f32 = 20.0;

/// The part of `Renderer::ShadowMaps::UpdateSplits` (0x00453740) at 0x00453778 to 0x004537B1: the camera's float +0x138
/// (its slot 0x98, `ICameraInternal::GetFloat138` 0x004656A0), which `CClientExoApp::FrameUpdate` (0x005D7560) sets
/// from the explore camera's zoom (`rendering::scene_camera::frame_update_split_blend`), moves both reaches out by the
/// same length once it is above [`SPLIT_BLEND_FROM`]: d = blend x ([`SPLIT_BLEND_REACH`] - near), near + d and far + d.
/// At or under it the reaches stand (the float is widened to the double for the compare, as the x87 does). Both reaches
/// take the same d, so holding the far to the near ([`update_splits_slices`]) before or after it gives the same pair.
pub fn update_splits_widened(near: f32, far: f32, blend: f32) -> (f32, f32) {
    if f64::from(blend) > SPLIT_BLEND_FROM {
        let d = (SPLIT_BLEND_REACH - near) * blend;
        (near + d, far + d)
    } else {
        (near, far)
    }
}

/// The part of `Renderer::ShadowMaps::UpdateSplits` (0x00453740) at 0x004537B9 to 0x0045383B: the two maps' slices of
/// the view. The near map runs from the camera's near clip (`s_cameraNear` 0x00BF20A4, stored to +0xC0) to the near
/// reach (+0xC4). The far map starts at the near reach (+0x790) and runs to the far reach, held to at least the near
/// and then capped at the camera's far clip (`s_cameraFar` 0x00BF20A8; the compares at 0x004537E9 and 0x0045380A,
/// stored to +0x794). `SetCamera` (0x00452960) sets both clips from the camera (its slots 0x94 and 0x40).
pub fn update_splits_slices(camera_near: f32, camera_far: f32, near: f32, far: f32) -> [(f32, f32); 2] {
    // 0x004537F0 and 0x00453813 also take their branches when unordered.
    let held = if far > near { far } else { near };
    let far = if camera_far > held { held } else { camera_far };
    [(camera_near, near), (near, far)]
}

#[cfg(test)]
mod tests;
