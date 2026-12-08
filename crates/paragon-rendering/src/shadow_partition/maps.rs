//! Shadow map resolution and blur by graphics detail.

use crate::shadow_maps::ShadowMaps;

/// A map's side at detail level 3 (0x00455580, the level stored first by 0x004556E0).
const SIDE_AT_MOST_DETAIL: usize = 1024;
/// A map's side at the levels below 3, and with no maps (0x00455580).
pub const SIDE: usize = 512;
/// The least detail level whose near map is blurred (`BlurPartition` 0x004518E0).
const NEAR_BLUR_FROM: i32 = 2;

/// The sun's maps as a level gives them: their side and whether the near one is blurred.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Maps {
    pub size: usize,
    pub near_blurred: bool,
}

impl ShadowMaps {
    /// The maps the flag and level give: none while off or at level 0; else level 1 and 2 give a side of 512 and 3
    /// gives 1024 (0x00455580), the near map blurred at 2 and 3 (0x004518E0).
    pub fn maps(&self) -> Option<Maps> {
        match self.detail() {
            _ if !self.enabled() => None,
            0 => None,
            detail => Some(Maps {
                size: if detail == crate::shadow_maps::DETAIL_MOST {
                    SIDE_AT_MOST_DETAIL
                } else {
                    SIDE
                },
                near_blurred: detail >= NEAR_BLUR_FROM,
            }),
        }
    }
}

#[cfg(test)]
mod tests;
