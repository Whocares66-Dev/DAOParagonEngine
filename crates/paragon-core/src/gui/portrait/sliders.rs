//! Character creation portrait slider changes and the background setter.

use crate::gui::{panels::appearance, tree::Tree};

/// The paper creature's portrait settings the appearance page's portrait sliders have moved (0x32 to 0x39): the values
/// the movie wrote, as `GUIPaperdoll::SetPortrait*` store them in the creature's +0x598 record (LookUpDown 0x007FF310,
/// TurnLeftRight 0x007FF350, CameraDistance 0x007FF390, MoveLeftRight 0x007FF3D0, MoveUpDown 0x007FF410, Background
/// 0x007FF450, Expression 0x007FF4E0), each ending in `CCCreature::RenderPortrait`. The Background setter also writes
/// the party hero's own record (0x007FF450).
pub fn paper_moves(tree: &Tree) -> Vec<(u8, f32)> {
    let mut moves = appearance::moved(&tree.appearance.sliders);
    moves.retain(|(id, _)| (FIRST_PORTRAIT_SLIDER..=LAST_PORTRAIT_SLIDER).contains(id));
    moves
}

/// The first and the last of the appearance page's portrait sliders' ids (Look Up / Down, 0x32, to Expression, 0x39).
const FIRST_PORTRAIT_SLIDER: u8 = 0x32;
const LAST_PORTRAIT_SLIDER: u8 = 0x39;

/// The backdrop a party member's portrait shows (`PortraitProperties.PortraitTint`, its record's +0x6C): what
/// `SetPortraitBackground` (0x007FF450) wrote the hero's record, else its row's (`ReadPortraitRow` 0x007F3740).
pub fn member_tint(background: Option<f32>, row: impl FnOnce() -> i32) -> i32 {
    background.map_or_else(row, |b| b.round() as i32)
}

/// The Background slider's id, as `CharGenStartAppearanceScene` adds it to the screen (`PUSH 0x38`, 0x0073A438).
pub const BACKGROUND_SLIDER: u8 = 0x38;

/// Of the paper moves, those whose setters end in `CCCreature::RenderPortrait` (0x0069ED50), so the paper creature's
/// portrait is made again when they change: every portrait slider's but the Background's, whose setter
/// (`SetPortraitBackground` 0x007FF450) calls no render.
pub fn rendering_moves(mut moves: Vec<(u8, f32)>) -> Vec<(u8, f32)> {
    moves.retain(|(id, _)| *id != BACKGROUND_SLIDER);
    moves
}

#[cfg(test)]
#[path = "sliders_tests.rs"]
mod tests;
