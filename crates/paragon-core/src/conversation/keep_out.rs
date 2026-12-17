//! `GameModeDialog`'s box that walkers are kept out of.

use crate::math::Vec2;
use crate::math::Vec3;

/// The dialogue mode's box in xy that walkers are kept out of (`GameModeDialog` +0x2D0..+0x2E4, tested by
/// `IsPointInBounds` 0x0068CCF0; a line with no cut writes it as the speaker's and the camera partner's box, a line
/// with a cut as the cutscene's stage bounds: [`KeepOut::around`], [`KeepOut::from_stage`]), and the creatures it has
/// held (`AddKeptCreature` 0x0068F820, the mode's vector at +0x2F0).
///
/// The kept walkers are a set, never cleared, as the mode is: `GameModeDialog` is made once
/// (`GameModeController::Initialize` 0x00641A1B, the one caller of its constructor 0x00690E70) and its vector is
/// touched only by `AddKeptCreature` and the destructor, so every leave answers every walker ever kept, in this
/// session. That is observable: the leave writes 0 into the timer of the walker's movement record whatever has made it
/// wait since, so a walker kept in an early conversation and blocked by something else later has that wait cut short by
/// a later conversation's end. What is not observable is the vector's duplicates (a walker held again after its state
/// left 4) and its order (each walker's write is its own), so a set keeps one of each, in id order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeepOut {
    pub min: Vec2,
    pub max: Vec2,
    pub kept: std::collections::BTreeSet<u32>,
}

/// What the walker's movement record is set to when it is held: state 4 with a timer of `i32::MAX` (0x7FFFFFFF).
pub const KEPT_STATE: i32 = 4;
pub const KEPT_TIMER: i32 = i32::MAX;

impl KeepOut {
    /// The box a line with no cut sets (`GameModeDialog::ShowLine` 0x0068E250, 0x0068EA0A-0x0068EA77 (not
    /// 0x0068E3A0-0x0068E43A, the speaker's name and the old cut's teardown, nor 0x0068E4A5, a string's text): MINPS,
    /// MAXPS, then 1.0 off each minimum and on each maximum): the speaker's place and the camera partner's, the least
    /// and the most of each axis, widened by 1.0 in x and y (z is stored but never tested).
    pub fn around(&mut self, speaker: Vec3, partner: Vec3) {
        self.min = Vec2::new(speaker.x.min(partner.x) - 1.0, speaker.y.min(partner.y) - 1.0);
        self.max = Vec2::new(speaker.x.max(partner.x) + 1.0, speaker.y.max(partner.y) + 1.0);
    }

    /// A line's cut sets it from the stage (`CutscenePlayer::GetStageBounds` 0x007D2CA0, written straight into +0x2D0
    /// and +0x2E0 at 0x0068E5A5, the call at 0x0068E5B9):
    /// [`stage_bounds`](crate::conversation::cutscene::actor_list::stage_bounds)' answer; where the stage has none (it
    /// answers false), the box stands as it was.
    pub fn from_stage(&mut self, bounds: Option<(Vec3, Vec3)>) {
        if let Some((min, max)) = bounds {
            self.min = Vec2::new(min.x, min.y);
            self.max = Vec2::new(max.x, max.y);
        }
    }

    /// Part of the dialogue mode's leave (`GameModeDialog::Leave` 0x006910D0, after the conversation is deleted): the
    /// box is zeroed (+0x2D0..+0x2EC, so nothing is inside it) and the walkers it held are answered, to have their
    /// wait's timer set to 0 ([`crate::ai::in_way::Blocked::release`]; the leave's loop over +0x2F4 does this to each
    /// one that still exists). The vector is the mode's own, and only its constructors, `AddKeptCreature` (0x0068F820)
    /// and the destructor's tidy touch it (every `GameModeDialog` function read for +0x2F0): every leave answers every
    /// walker ever kept, and a wait begun since for another reason has its timer set to 0 too (see [`KeepOut`] for why
    /// the set is kept whole).
    pub fn leave(&mut self) -> Vec<u32> {
        self.min = Vec2::ZERO;
        self.max = Vec2::ZERO;
        self.kept.iter().copied().collect()
    }

    /// `IsPointInBounds` (0x0068CCF0): strictly inside the box in xy.
    pub fn is_point_in_bounds(&self, xy: Vec2) -> bool {
        self.min.x < xy.x && xy.x < self.max.x && self.min.y < xy.y && xy.y < self.max.y
    }

    /// `CSSubActionHandler::KeepWalkerOutOfConversation` (0x007A3B90, called at 0x007A961A on every walking update):
    /// only in game mode 4 (`dialogue`), for a creature with a movement record not already in state 4
    /// (`movement_state`); the point `2 x personal_space` ahead of the walker along its `direction` is looked at, and a
    /// walker outside the box with that point inside it is held (state 4, timer 0x7FFFFFFF) and kept. Answers whether
    /// it was held.
    pub fn keep_walker_out_of_conversation(
        &mut self,
        dialogue: bool,
        movement_state: Option<i32>,
        id: u32,
        at: Vec2,
        direction: Vec2,
        personal_space: f32,
    ) -> bool {
        if !dialogue || movement_state.is_none_or(|s| s == KEPT_STATE) {
            return false;
        }
        let reach = personal_space + personal_space;
        let ahead = at + direction * reach;
        if self.is_point_in_bounds(at) || !self.is_point_in_bounds(ahead) {
            return false;
        }
        self.kept.insert(id);
        true
    }
}
