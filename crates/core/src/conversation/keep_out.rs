//! `GameModeDialog`'s box that walkers are kept out of.

use crate::math::Vec2;
use crate::math::Vec3;

/// The dialogue mode's box in xy that walkers are kept out of (`GameModeDialog` +0x2D0..+0x2E4, tested by `IsPointInBounds`
/// 0x0068CCF0; a line with no cut writes it as the speaker's and the camera partner's box, a line with a cut as the cutscene's
/// stage bounds: [`KeepOut::around`], [`KeepOut::from_stage`]), and the creatures it has held (`AddKeptCreature` 0x0068F820, the mode's vector at +0x2F0).
///
/// The kept walkers are a set, never cleared, as the mode is: `GameModeDialog` is made once (`GameModeController::Initialize`
/// 0x00641A1B, the one caller of its constructor 0x00690E70) and its vector is touched only by `AddKeptCreature` and the destructor, so
/// every leave answers every walker ever kept, in this session. That is observable: the leave writes 0 into the timer of the walker's
/// movement record whatever has made it wait since, so a walker kept in an early conversation and blocked by something else later has
/// that wait cut short by a later conversation's end. What is not observable is the vector's duplicates (a walker held again after
/// its state left 4) and its order (each walker's write is its own), so a set keeps one of each, in id order.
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
    /// The box a line with no cut sets (`GameModeDialog::ShowLine` 0x0068E250, 0x0068EA0A-0x0068EA77 (not 0x0068E3A0-0x0068E43A, the speaker's name and the old cut's teardown, nor 0x0068E4A5, a string's text): MINPS, MAXPS, then 1.0 off each minimum and on each maximum): the speaker's place and
    /// the camera partner's, the least and the most of each axis, widened by 1.0 in x and y (z is stored but never tested).
    pub fn around(&mut self, speaker: Vec3, partner: Vec3) {
        self.min = Vec2::new(speaker.x.min(partner.x) - 1.0, speaker.y.min(partner.y) - 1.0);
        self.max = Vec2::new(speaker.x.max(partner.x) + 1.0, speaker.y.max(partner.y) + 1.0);
    }

    /// A line's cut sets it from the stage (`CutscenePlayer::GetStageBounds` 0x007D2CA0, written straight into +0x2D0 and +0x2E0
    /// at 0x0068E5A5, the call at 0x0068E5B9): [`stage_bounds`]' answer; where the stage has none (it answers false), the box stands as it was.
    pub fn from_stage(&mut self, bounds: Option<(Vec3, Vec3)>) {
        if let Some((min, max)) = bounds {
            self.min = Vec2::new(min.x, min.y);
            self.max = Vec2::new(max.x, max.y);
        }
    }

    /// The dialogue mode's leave (`GameModeDialog::Leave` 0x006910D0, after the conversation is deleted): the box is zeroed
    /// (+0x2D0..+0x2EC, so nothing is inside it) and the walkers it held are answered, to have their wait's timer set to 0
    /// ([`crate::ai::in_way::Blocked::release`]; the leave's loop over +0x2F4 does this to each one that still exists). The vector is
    /// the mode's own, and only its constructors, `AddKeptCreature` (0x0068F820) and the destructor's tidy touch it (every
    /// `GameModeDialog` function read for +0x2F0): every leave answers every walker ever kept, and a wait begun since for another
    /// reason has its timer set to 0 too (see [`KeepOut`] for why the set is kept whole).
    pub fn leave(&mut self) -> Vec<u32> {
        self.min = Vec2::ZERO;
        self.max = Vec2::ZERO;
        self.kept.iter().copied().collect()
    }

    /// `IsPointInBounds` (0x0068CCF0): strictly inside the box in xy.
    pub fn is_point_in_bounds(&self, xy: Vec2) -> bool {
        self.min.x < xy.x && xy.x < self.max.x && self.min.y < xy.y && xy.y < self.max.y
    }

    /// `CSSubActionHandler::KeepWalkerOutOfConversation` (0x007A3B90, called at 0x007A961A on every walking update): only in
    /// game mode 4 (`dialogue`), for a creature with a movement record not already in state 4 (`movement_state`); the point
    /// `2 x personal_space` ahead of the walker along its `direction` is looked at, and a walker outside the box with that
    /// point inside it is held (state 4, timer 0x7FFFFFFF) and kept. Answers whether it was held.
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::cutscene::actor_list::stage_bounds;
    use crate::math::Quat;

    /// A line with no cut sets the box from the speaker and the camera partner, a metre wider in x and y; a line's cut sets it from
    /// the stage (a stage that answers none leaves the box as it was) (ShowLine 0x0068E250, GetStageBounds 0x007D2CA0).
    #[test]
    fn the_box_comes_from_the_speaker_and_partner_or_the_stage() {
        let mut keep = KeepOut::default();
        keep.around(Vec3::new(5.0, 1.0, 9.0), Vec3::new(3.0, 4.0, 0.0));
        assert_eq!((keep.min, keep.max), (Vec2::new(2.0, 0.0), Vec2::new(6.0, 5.0)));
        keep.from_stage(None);
        assert_eq!((keep.min, keep.max), (Vec2::new(2.0, 0.0), Vec2::new(6.0, 5.0)));
        keep.from_stage(stage_bounds(
            &[Vec3::new(0.0, 0.0, 0.0), Vec3::new(4.0, 2.0, 1.0)],
            Vec3::new(10.0, 0.0, 0.0),
            Quat::IDENTITY,
        ));
        assert_eq!((keep.min, keep.max), (Vec2::new(9.0, -1.0), Vec2::new(15.0, 3.0)));
        assert!(
            keep.is_point_in_bounds(Vec2::new(12.0, 1.0)) && !keep.is_point_in_bounds(Vec2::new(15.0, 1.0)),
            "strictly inside"
        );
    }

    /// The box 0..10 in x and y that the KeepWalkerOutOfConversation (0x007A3B90) tests below walk toward, with nobody kept.
    fn ten_box() -> KeepOut {
        KeepOut {
            min: Vec2::new(0.0, 0.0),
            max: Vec2::new(10.0, 10.0),
            kept: Default::default(),
        }
    }

    /// IsPointInBounds 0x0068CCF0 returns 1 at 0x0068CD3A when the point is strictly inside on both axes.
    #[test]
    fn is_point_in_bounds_holds_a_point_strictly_inside() {
        let keep = ten_box();
        assert!(keep.is_point_in_bounds(Vec2::new(5.0, 5.0)));
        assert!(keep.is_point_in_bounds(Vec2::new(0.001, 9.999)));
    }

    /// IsPointInBounds 0x0068CCF0 (0x0068CD03, 0x0068CD14): x at or past either x edge is outside, whatever y is.
    #[test]
    fn is_point_in_bounds_rejects_x_outside_whatever_y() {
        let keep = ten_box();
        for x in [-1.0, 0.0, 10.0, 11.0] {
            assert!(!keep.is_point_in_bounds(Vec2::new(x, 5.0)), "x {x}");
        }
    }

    /// IsPointInBounds 0x0068CCF0 (0x0068CD26, 0x0068CD38): y at or past either y edge is outside, whatever x is.
    #[test]
    fn is_point_in_bounds_rejects_y_outside_whatever_x() {
        let keep = ten_box();
        for y in [-1.0, 0.0, 10.0, 11.0] {
            assert!(!keep.is_point_in_bounds(Vec2::new(5.0, y)), "y {y}");
        }
    }

    /// IsPointInBounds 0x0068CCF0: `TEST AH,0x41` takes C3 (equal) as a miss, so every edge and corner is outside.
    #[test]
    fn is_point_in_bounds_counts_every_edge_as_outside() {
        let keep = ten_box();
        for p in [
            Vec2::new(0.0, 5.0),
            Vec2::new(10.0, 5.0),
            Vec2::new(5.0, 0.0),
            Vec2::new(5.0, 10.0),
            Vec2::new(0.0, 0.0),
            Vec2::new(10.0, 10.0),
        ] {
            assert!(!keep.is_point_in_bounds(p), "{p:?}");
        }
    }

    /// IsPointInBounds 0x0068CCF0: an unordered FCOMPP sets C0|C3, so a NaN coordinate jumps to the 0 at 0x0068CD42.
    #[test]
    fn is_point_in_bounds_rejects_nan() {
        let keep = ten_box();
        assert!(!keep.is_point_in_bounds(Vec2::new(f32::NAN, 5.0)));
        assert!(!keep.is_point_in_bounds(Vec2::new(5.0, f32::NAN)));
    }

    /// IsPointInBounds 0x0068CCF0: a box empty or inverted on an axis holds no point.
    #[test]
    fn is_point_in_bounds_holds_nothing_in_an_empty_or_inverted_box() {
        let empty = KeepOut::default();
        assert!(!empty.is_point_in_bounds(Vec2::ZERO));
        let inverted = KeepOut {
            min: Vec2::new(10.0, 0.0),
            max: Vec2::new(0.0, 10.0),
            kept: Default::default(),
        };
        assert!(!inverted.is_point_in_bounds(Vec2::new(5.0, 5.0)));
    }

    /// KeepWalkerOutOfConversation 0x007A3B90 returns at 0x007A3BB0 outside game mode 4: a walker that would be held in the
    /// dialogue mode is neither held nor kept.
    #[test]
    fn keep_walker_out_of_conversation_does_nothing_outside_the_dialogue_mode() {
        let mut keep = ten_box();
        let toward = Vec2::new(1.0, 0.0);
        assert!(!keep.keep_walker_out_of_conversation(false, Some(0), 1, Vec2::new(-1.0, 5.0), toward, 1.0));
        assert!(keep.kept.is_empty());
    }

    /// 0x007A3BC3 and 0x007A3BC9: no movement record, or one already in state 4, and the walker is left be and not kept.
    #[test]
    fn keep_walker_out_of_conversation_skips_a_walker_with_no_record_or_already_waiting() {
        let mut keep = ten_box();
        let toward = Vec2::new(1.0, 0.0);
        assert!(!keep.keep_walker_out_of_conversation(true, None, 1, Vec2::new(-1.0, 5.0), toward, 1.0));
        assert!(!keep.keep_walker_out_of_conversation(true, Some(KEPT_STATE), 1, Vec2::new(-1.0, 5.0), toward, 1.0));
        assert!(keep.kept.is_empty());
        // Any other state (nothing, search again, settling) is looked at.
        for state in [0, 2, 3] {
            assert!(keep.keep_walker_out_of_conversation(true, Some(state), 1, Vec2::new(-1.0, 5.0), toward, 1.0));
        }
    }

    /// 0x007A3C52-0x007A3C67: a walker outside the box whose point ahead is inside it is held (state 4, timer 0x7FFFFFFF, which is
    /// what the walk step writes through `Blocked::keep`) and its id added to the kept list.
    #[test]
    fn keep_walker_out_of_conversation_holds_and_keeps_a_walker_stepping_in() {
        let mut keep = ten_box();
        assert!(keep.keep_walker_out_of_conversation(true, Some(0), 7, Vec2::new(-1.5, 5.0), Vec2::new(1.0, 0.0), 1.0));
        assert_eq!(keep.kept, [7].into());
        let mut blocked = crate::ai::in_way::Blocked::Clear;
        blocked.keep();
        assert_eq!(blocked, crate::ai::in_way::Blocked::Waiting(KEPT_TIMER));
        assert_eq!(blocked.state(), KEPT_STATE);
        assert_eq!(KEPT_TIMER, 0x7FFF_FFFF);
        // From below, along y, the same.
        assert!(keep.keep_walker_out_of_conversation(true, Some(0), 8, Vec2::new(5.0, -0.5), Vec2::new(0.0, 1.0), 1.0));
        assert_eq!(keep.kept, [7, 8].into());
    }

    /// The first IsPointInBounds (0x007A3C39): a walker already inside the box is not held, even walking deeper in.
    #[test]
    fn keep_walker_out_of_conversation_leaves_a_walker_already_inside() {
        let mut keep = ten_box();
        assert!(!keep.keep_walker_out_of_conversation(true, Some(0), 1, Vec2::new(5.0, 5.0), Vec2::new(1.0, 0.0), 1.0));
        assert!(keep.kept.is_empty());
    }

    /// The second IsPointInBounds (0x007A3C49): a walker outside whose point ahead is outside too is not held, and nor is one
    /// walking away from the box.
    #[test]
    fn keep_walker_out_of_conversation_leaves_a_walker_whose_point_ahead_is_outside() {
        let mut keep = ten_box();
        assert!(!keep.keep_walker_out_of_conversation(
            true,
            Some(0),
            1,
            Vec2::new(-5.0, 5.0),
            Vec2::new(1.0, 0.0),
            1.0
        ));
        assert!(!keep.keep_walker_out_of_conversation(
            true,
            Some(0),
            1,
            Vec2::new(-1.0, 5.0),
            Vec2::new(-1.0, 0.0),
            1.0
        ));
        assert!(keep.kept.is_empty());
    }

    /// 0x007A3BEF `FADD ST0,ST0`: the point looked at is two personal spaces ahead, not one.
    #[test]
    fn keep_walker_out_of_conversation_looks_two_personal_spaces_ahead() {
        let mut keep = ten_box();
        let toward = Vec2::new(1.0, 0.0);
        // 1.5 m out with a space of 1.0: one space ahead (-0.5) is outside, two (0.5) inside.
        assert!(keep.keep_walker_out_of_conversation(true, Some(0), 1, Vec2::new(-1.5, 5.0), toward, 1.0));
        // 2.5 m out with a space of 1.0: two spaces ahead (-0.5) is still outside.
        assert!(!keep.keep_walker_out_of_conversation(true, Some(0), 2, Vec2::new(-2.5, 5.0), toward, 1.0));
        // The same 2.5 m with a space of 1.5: three metres ahead (0.5) is inside.
        assert!(keep.keep_walker_out_of_conversation(true, Some(0), 3, Vec2::new(-2.5, 5.0), toward, 1.5));
        assert_eq!(keep.kept, [1, 3].into());
    }

    /// IsPointInBounds 0x0068CCF0 (`TEST AH,0x41` after each compare): the box is strict, so a point ahead exactly on its edge is
    /// outside, and a walker standing on the edge counts as outside too.
    #[test]
    fn keep_walker_out_of_conversation_counts_the_edge_as_outside() {
        let mut keep = ten_box();
        let toward = Vec2::new(1.0, 0.0);
        assert!(!keep.keep_walker_out_of_conversation(true, Some(0), 1, Vec2::new(-2.0, 5.0), toward, 1.0));
        assert!(keep.keep_walker_out_of_conversation(true, Some(0), 2, Vec2::new(0.0, 5.0), toward, 1.0));
        assert_eq!(keep.kept, [2].into());
    }

    /// `GameModeDialog::ShowLine` 0x0068E250, 0x0068EA0A-0x0068EA77: a line with no cut boxes its speaker's place and its camera
    /// partner's (MINPS, MAXPS), then takes a metre off each minimum and puts one on each maximum, in x and y.
    #[test]
    fn game_mode_dialog_show_line_boxes_the_speaker_and_partner_widened_by_a_metre() {
        let mut keep = KeepOut::default();
        keep.around(Vec3::new(3.0, -1.0, 5.0), Vec3::new(1.0, 2.0, 0.0));
        assert_eq!((keep.min, keep.max), (Vec2::new(0.0, -2.0), Vec2::new(4.0, 3.0)));
    }

    /// `GameModeDialog::ShowLine` 0x0068E250 (`GetStageBounds` called at 0x0068E5B9 into +0x2D0 and +0x2E0): a line cut's stage
    /// writes the box as the stage gives it; a stage that gives none leaves the box as it was.
    #[test]
    fn game_mode_dialog_show_line_sets_the_box_from_a_line_cuts_stage() {
        let mut keep = KeepOut::default();
        keep.around(Vec3::ZERO, Vec3::new(1.0, 1.0, 0.0));
        keep.from_stage(None);
        assert_eq!((keep.min, keep.max), (Vec2::new(-1.0, -1.0), Vec2::new(2.0, 2.0)));
        keep.from_stage(stage_bounds(
            &[Vec3::new(4.0, 2.0, 1.0)],
            Vec3::new(10.0, 0.0, 0.0),
            Quat::IDENTITY,
        ));
        assert_eq!((keep.min, keep.max), (Vec2::new(13.0, 1.0), Vec2::new(15.0, 3.0)));
    }
}
