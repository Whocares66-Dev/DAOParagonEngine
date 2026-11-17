//! `EC::Cutscene::Actor`'s travel: the extended list, category 20's crossing and `ApplyBlendGads`.

use crate::conversation::cutscene::actor::get_stage_local_orientation;
use crate::math::Quat;
use crate::math::Vec3;

/// A clip's travel kept on an actor's extended list at its end (`AddExtendedGadAtEnd` 0x007D9450), applied each step after the
/// live clips: its stage-local `position`, its `orientation`, a blend `weight` (none for a direct entry, a negative word in
/// the exe) and whether it sets ApplyFutureGads (+0x20).
#[derive(Clone, Copy, Debug)]
pub struct Extended {
    pub position: Vec3,
    pub orientation: Quat,
    pub weight: Option<f32>,
    pub future: bool,
}

/// `GetExtendedGadOrientation` (0x007D3A90): the product of the extended entries that are direct (a negative word) and set
/// ApplyFutureGads (+0x20, 0x007D3B65), each new one on the left: `entry x product` (0x007D3B80). An entry that does not set it
/// still turns the actor itself (`ApplyExtendedGads`), but not the clips after it.
pub fn get_extended_gad_orientation(extended: &[Extended]) -> Quat {
    extended
        .iter()
        .filter(|e| e.weight.is_none() && e.future)
        .fold(Quat::IDENTITY, |product, e| e.orientation * product)
}

/// An actor's place and turn while its clips are applied.
#[derive(Clone, Copy, Debug)]
pub struct Placed {
    pub position: Vec3,
    pub orientation: Quat,
}

/// The crossing of category 20 (`UpdateBetweenCategories` 0x007D8610 -> `ApplyExtendedGads` 0x007D84A0 at 0x007D8642, then
/// `ApplyBlendGads` 0x007D8240 at 0x007D8649). Each extended entry in the order they were made: a stored weight of 0 or more
/// goes on the blend list (0x007D8557..0x007D85F4), a negative one is added directly, its position as stored (turned by the
/// stage's `stage_turn`) and its orientation multiplied onto the stage-local turn, `ext x local` (0x007D85B9), so the world
/// turn becomes `stage x ext x conj(stage) x cur`. A weight that is NaN goes on the blend list too (`FCOMP` at 0x007D8559,
/// `TEST AH, 0x41`: only a strictly negative weight is direct). Then the blend list `blend` (weight, position,
/// orientation) is resolved and cleared ([`apply_blend_gads`] 0x007D8240). The extended entries follow the live clips on the
/// list, in the order they were made (`AddExtendedGad` 0x007D81E0 pushes at the end, from `AddExtendedGadAtEnd` 0x007D9450 as an
/// action ends), which is by stop, ties by the action vector's order (`Advance` 0x007DA1E0 updates the actions in it). `placed` is none for an actor
/// not placed yet, which the blends then leave be. True when an entry moved the actor (the engine's `SetStagePlace` ran).
pub fn cross_twenty(
    placed: &mut Option<Placed>,
    stage_turn: Quat,
    extended: &[Extended],
    blend: &mut Vec<(f32, Vec3, Quat)>,
) -> bool {
    let mut moved = false;
    for e in extended {
        match e.weight {
            None => {
                moved = true;
                if let Some(p) = placed.as_mut() {
                    // GetStageLocalPosition plus the stored position (`ADDPS` at 0x007D8591), set back by SetStagePlace
                    // (CALL 0x007D859C): the world place gains the position turned by the stage.
                    p.position += stage_turn.rotate(e.position);
                    // The entry times the stage-local turn (`Multiply` CALL 0x007D85B9, the entry first), set back by
                    // SetStageLocalOrientation (CALL 0x007D85C4): the world turn becomes `stage x ext x conj(stage) x cur`.
                    let local = get_stage_local_orientation(p.orientation, stage_turn);
                    p.orientation = stage_turn * (e.orientation * local);
                }
            }
            Some(w) => blend.push((w, e.position, e.orientation)),
        }
    }
    let applied = apply_blend_gads(placed.as_mut(), stage_turn, blend);
    moved || applied
}

/// The weights' sum the blend list must pass before it applies (`FCOMP double ptr [0x00B231B0]` at 0x007D8316, a double
/// 1e-6 the float sum is compared against, strictly: `TEST AH, 0x41` at 0x007D831E skips on less or equal).
pub const BLEND_WEIGHT_MIN: f64 = 1e-6;

/// `EC::Cutscene::Actor::ApplyBlendGads` (0x007D8240): the actor's blend list (+0x538; weight, position, orientation each)
/// resolved and cleared. The weights are summed in order from 0 (0x007D82A3..0x007D8310, each sum kept as a float); with
/// the sum W above [`BLEND_WEIGHT_MIN`], each entry in order has `s = w / W` (0x007D83C2) and moves the actor in the stage's
/// frame: its stage-local place (`GetStageLocalPosition` CALL 0x007D842A) plus the position times `s` (0x007D83E2..0x007D843D)
/// set back by `SetStagePlace` (CALL 0x007D8448), so the world place gains the position turned by `stage_turn`, times `s`;
/// its stage-local turn (`GetStageLocalOrientation` CALL 0x007D8456) multiplied on the left by `Slerp(UnitW, quat, s)`
/// (0x007D840C..0x007D8417, `Multiply` CALL 0x007D8469) and set back by `SetStageLocalOrientation` (CALL 0x007D8474), so the
/// world turn becomes `stage x slerp x conj(stage) x cur`. The list is emptied whether or not (`_Tidy` CALL 0x007D8485).
/// Alone, an entry applies whole at any weight above the minimum; entries of weight 0 alone change nothing. `placed` is
/// none for an actor not placed yet, left be. True when an entry was applied.
pub fn apply_blend_gads(mut placed: Option<&mut Placed>, stage_turn: Quat, blend: &mut Vec<(f32, Vec3, Quat)>) -> bool {
    let list = std::mem::take(blend);
    let total = list.iter().fold(0.0f32, |sum, b| b.0 + sum);
    if f64::from(total) <= BLEND_WEIGHT_MIN {
        return false;
    }
    for (w, position, orientation) in list {
        let s = w / total;
        if let Some(p) = placed.as_deref_mut() {
            p.position += stage_turn.rotate(position * s);
            let local = get_stage_local_orientation(p.orientation, stage_turn);
            p.orientation = stage_turn * (Quat::IDENTITY.slerp(orientation, s) * local);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::cutscene::tests_support::near;
    use crate::conversation::cutscene::tests_support::near_turn;

    /// Fixture: an actor's place and turn before the blend list is resolved.
    fn standing_at() -> Placed {
        Placed {
            position: Vec3::new(10.0, -2.0, 1.0),
            orientation: Quat::from_rotation_z(0.4),
        }
    }

    /// 0x007D8312..0x007D8321: the float sum of the weights is compared with the double 1e-6 at 0x00B231B0, strictly; at
    /// or below it nothing moves (a lone weight of 0, an empty list, a sum of the float nearest 1e-6, which is below the
    /// double), above it the list applies.
    #[test]
    fn apply_blend_gads_0x007d8240_applies_only_above_the_minimum() {
        let entry = |w: f32| (w, Vec3::new(3.0, 0.0, 0.0), Quat::from_rotation_x(0.5));
        for list in [
            vec![],
            vec![entry(0.0)],
            vec![entry(BLEND_WEIGHT_MIN as f32)],
            vec![entry(0.0), entry(0.0)],
        ] {
            let mut placed = standing_at();
            let mut blend = list;
            assert!(!apply_blend_gads(Some(&mut placed), Quat::IDENTITY, &mut blend));
            assert_eq!(placed.position, standing_at().position);
            assert_eq!(placed.orientation, standing_at().orientation);
        }
        let mut placed = standing_at();
        let mut blend = vec![entry(2.0 * BLEND_WEIGHT_MIN as f32)];
        assert!(apply_blend_gads(Some(&mut placed), Quat::IDENTITY, &mut blend));
        assert!(
            near(placed.position, Vec3::new(13.0, -2.0, 1.0)),
            "{:?}",
            placed.position
        );
    }

    /// 0x007D82FF..0x007D830C: the sum is stored as a float after each weight (`FSTP float`), in list order from 0. Two
    /// weights of 1 after 16777216 each round away, so the first entry's share is exactly 1; a sum kept wider would be
    /// 16777218 and the share less.
    #[test]
    fn apply_blend_gads_0x007d8240_sums_the_weights_in_order_as_a_float() {
        let big = 16_777_216.0;
        let mut placed = Placed {
            position: Vec3::ZERO,
            orientation: Quat::IDENTITY,
        };
        let mut blend = vec![
            (big, Vec3::new(big, 0.0, 0.0), Quat::IDENTITY),
            (1.0, Vec3::ZERO, Quat::IDENTITY),
            (1.0, Vec3::ZERO, Quat::IDENTITY),
        ];
        assert!(apply_blend_gads(Some(&mut placed), Quat::IDENTITY, &mut blend));
        assert!((placed.position.x - big).abs() < 0.5, "{:?}", placed.position);
    }

    /// FDIV at 0x007D83C2: each entry's share is its weight over the sum, so a lone entry of any weight applies whole and
    /// entries split the move by their weights.
    #[test]
    fn apply_blend_gads_0x007d8240_shares_by_weight_over_the_sum() {
        let mut placed = standing_at();
        let mut blend = vec![(0.01, Vec3::new(5.0, 0.0, 0.0), Quat::IDENTITY)];
        apply_blend_gads(Some(&mut placed), Quat::IDENTITY, &mut blend);
        assert!(
            near(placed.position, Vec3::new(15.0, -2.0, 1.0)),
            "{:?}",
            placed.position
        );
        let mut placed = standing_at();
        let mut blend = vec![
            (1.0, Vec3::new(4.0, 0.0, 0.0), Quat::IDENTITY),
            (3.0, Vec3::new(0.0, 8.0, 0.0), Quat::IDENTITY),
        ];
        apply_blend_gads(Some(&mut placed), Quat::IDENTITY, &mut blend);
        // (4, 0, 0) x 1/4 + (0, 8, 0) x 3/4.
        assert!(
            near(placed.position, Vec3::new(11.0, 4.0, 1.0)),
            "{:?}",
            placed.position
        );
        // A turn at half share: slerp(identity, q, 1/2).
        let q = Quat::from_rotation_x(0.8);
        let mut placed = standing_at();
        let mut blend = vec![(1.0, Vec3::ZERO, q), (1.0, Vec3::ZERO, Quat::IDENTITY)];
        apply_blend_gads(Some(&mut placed), Quat::IDENTITY, &mut blend);
        assert!(near_turn(
            placed.orientation,
            Quat::IDENTITY.slerp(q, 0.5) * standing_at().orientation
        ));
    }

    /// 0x007D842A..0x007D8448: the share of the position is added to the stage-local place and set back by `SetStagePlace`,
    /// so the world place gains the position turned by the stage's turn; the stored position is not turned before.
    #[test]
    fn apply_blend_gads_0x007d8240_moves_the_place_in_the_stage_frame() {
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let mut placed = standing_at();
        let mut blend = vec![(1.0, Vec3::new(2.0, 0.0, 0.0), Quat::IDENTITY)];
        apply_blend_gads(Some(&mut placed), quarter, &mut blend);
        assert!(
            near(placed.position, Vec3::new(10.0, 0.0, 1.0)),
            "{:?}",
            placed.position
        );
    }

    /// 0x007D8456..0x007D8474: the slerped turn multiplies the stage-local turn on the left and is set back stage-local, so
    /// the world turn is `stage x slerp x conj(stage) x cur`, not `slerp x cur`.
    #[test]
    fn apply_blend_gads_0x007d8240_turns_in_the_stage_frame() {
        let stage = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let q = Quat::from_rotation_x(0.5);
        let mut placed = standing_at();
        let mut blend = vec![(1.0, Vec3::ZERO, q)];
        apply_blend_gads(Some(&mut placed), stage, &mut blend);
        let cur = standing_at().orientation;
        let expected = stage * (q * get_stage_local_orientation(cur, stage));
        assert!(near_turn(placed.orientation, expected), "{:?}", placed.orientation);
        assert!(near_turn(expected, Quat::from_rotation_y(0.5) * cur));
        assert!(!near_turn(placed.orientation, q * cur));
    }

    /// 0x007D8360..0x007D847C: the entries apply in list order, each from what the one before left, so a later entry's
    /// turn lands on the left of an earlier one's.
    #[test]
    fn apply_blend_gads_0x007d8240_applies_in_list_order() {
        let (a, b) = (Quat::from_rotation_x(0.6), Quat::from_rotation_z(0.6));
        let half = |q: Quat| Quat::IDENTITY.slerp(q, 0.5);
        let mut placed = standing_at();
        let mut blend = vec![(1.0, Vec3::new(2.0, 0.0, 0.0), a), (1.0, Vec3::new(0.0, 2.0, 0.0), b)];
        apply_blend_gads(Some(&mut placed), Quat::IDENTITY, &mut blend);
        let cur = standing_at().orientation;
        assert!(
            near_turn(placed.orientation, half(b) * half(a) * cur),
            "{:?}",
            placed.orientation
        );
        assert!(!near_turn(placed.orientation, half(a) * half(b) * cur));
        assert!(
            near(placed.position, Vec3::new(11.0, -1.0, 1.0)),
            "{:?}",
            placed.position
        );
    }

    /// `_Tidy` CALL 0x007D8485: the list is emptied whether or not its weights passed the minimum.
    #[test]
    fn apply_blend_gads_0x007d8240_always_empties_the_list() {
        let mut placed = standing_at();
        let mut blend = vec![(0.0, Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY)];
        apply_blend_gads(Some(&mut placed), Quat::IDENTITY, &mut blend);
        assert!(blend.is_empty());
        let mut blend = vec![(1.0, Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY)];
        apply_blend_gads(Some(&mut placed), Quat::IDENTITY, &mut blend);
        assert!(blend.is_empty());
        let mut blend = vec![(1.0, Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY)];
        assert!(apply_blend_gads(None, Quat::IDENTITY, &mut blend));
        assert!(blend.is_empty());
    }

    /// Clips that blend share the actor's turn by their weights, and a lone one applies whole (ApplyBlendGads 0x007D8240); a
    /// direct extended entry turns the actor at once and leaves the blend list empty.
    #[test]
    fn blended_clips_share_the_move_by_weight() {
        let at = |x: f32| {
            Some(Placed {
                position: Vec3::new(x, 0.0, 0.0),
                orientation: Quat::IDENTITY,
            })
        };
        let mut placed = at(0.0);
        let mut blend = vec![
            (1.0, Vec3::new(4.0, 0.0, 0.0), Quat::IDENTITY),
            (3.0, Vec3::new(4.0, 0.0, 0.0), Quat::IDENTITY),
        ];
        cross_twenty(&mut placed, Quat::IDENTITY, &[], &mut blend);
        assert!(
            (placed.unwrap().position.x - 4.0).abs() < 1e-5,
            "the shares add to one whole move"
        );
        assert!(blend.is_empty());
        let mut placed = at(0.0);
        let mut blend = vec![(0.0, Vec3::new(9.0, 0.0, 0.0), Quat::IDENTITY)];
        cross_twenty(&mut placed, Quat::IDENTITY, &[], &mut blend);
        assert_eq!(
            placed.unwrap().position,
            Vec3::ZERO,
            "a weight of nothing moves nothing"
        );
        let direct = Extended {
            position: Vec3::new(1.0, 0.0, 0.0),
            orientation: Quat::IDENTITY,
            weight: None,
            future: true,
        };
        let mut placed = at(0.0);
        cross_twenty(&mut placed, Quat::IDENTITY, &[direct], &mut Vec::new());
        assert_eq!(placed.unwrap().position, Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(get_extended_gad_orientation(&[direct]), Quat::IDENTITY);
    }

    /// Fixture: an extended entry of `position`, `orientation` and `weight` (none for a direct one).
    fn extended(position: Vec3, orientation: Quat, weight: Option<f32>) -> Extended {
        Extended {
            position,
            orientation,
            weight,
            future: false,
        }
    }

    /// 0x007D8583..0x007D859C: a direct entry's stored position is added to the actor's stage-local place and set back by
    /// SetStagePlace, so the world place gains it turned by the stage; the crossing answers that the actor moved.
    #[test]
    fn apply_extended_gads_0x007d84a0_a_direct_entry_moves_the_actor_in_the_stages_frame() {
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let mut placed = Some(standing_at());
        let entry = extended(Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY, None);
        assert!(cross_twenty(&mut placed, quarter, &[entry], &mut Vec::new()));
        let p = placed.map(|p| p.position);
        // (1, 0, 0) turned a quarter about z is (0, 1, 0): from (10, -2, 1) to (10, -1, 1).
        assert!(p.is_some_and(|p| near(p, Vec3::new(10.0, -1.0, 1.0))), "{p:?}");
    }

    /// 0x007D85A1..0x007D85C4: a direct entry multiplies onto the stage-local turn, the entry first, set back through
    /// SetStageLocalOrientation: the world turn becomes `stage x entry x conj(stage) x current`, not `entry x current`.
    #[test]
    fn apply_extended_gads_0x007d84a0_a_direct_entry_turns_the_actor_in_the_stages_frame() {
        let quarter = std::f32::consts::FRAC_PI_2;
        let stage = Quat::from_rotation_x(quarter);
        let turn = Quat::from_rotation_z(quarter);
        let current = standing_at().orientation;
        let mut placed = Some(standing_at());
        let entry = extended(Vec3::ZERO, turn, None);
        cross_twenty(&mut placed, stage, &[entry], &mut Vec::new());
        let o = placed.map(|p| p.orientation);
        let expected = stage * turn * stage.conjugate() * current;
        assert!(o.is_some_and(|o| near_turn(o, expected)), "{o:?}");
        assert!(
            !near_turn(expected, turn * current),
            "a turned stage changes the answer"
        );
        // Under the stage, a quarter about the stage's z is a quarter about the world's -y: +x goes to +z.
        let world = stage * turn * stage.conjugate();
        assert!(near(world.rotate(Vec3::X), Vec3::Z), "{:?}", world.rotate(Vec3::X));
    }

    /// FCOMP at 0x007D8559, TEST AH, 0x41 at 0x007D8560: an entry with a weight of 0 or more goes to AddBlendGad (0x007D85F4)
    /// instead of moving the actor directly; a lone weight of 0 is then below the blend's minimum and moves nothing, and a
    /// weight of 0 beside a live record takes no share of the move.
    #[test]
    fn apply_extended_gads_0x007d84a0_a_weight_of_zero_or_more_goes_on_the_blend_list() {
        let entry = extended(Vec3::new(5.0, 0.0, 0.0), Quat::from_rotation_z(1.0), Some(0.0));
        let mut placed = Some(standing_at());
        let mut blend = Vec::new();
        assert!(!cross_twenty(&mut placed, Quat::IDENTITY, &[entry], &mut blend));
        let p = placed.unwrap();
        assert_eq!(p.position, standing_at().position);
        assert_eq!(p.orientation, standing_at().orientation);
        assert!(blend.is_empty(), "the crossing clears the list");
        let mut placed = Some(standing_at());
        let mut blend = vec![(2.0, Vec3::new(0.0, 3.0, 0.0), Quat::IDENTITY)];
        assert!(cross_twenty(&mut placed, Quat::IDENTITY, &[entry], &mut blend));
        let p = placed.map(|p| p.position);
        assert!(p.is_some_and(|p| near(p, Vec3::new(10.0, 1.0, 1.0))), "{p:?}");
    }

    /// FCOMP at 0x007D8559 with a NaN weight is unordered (C0 and C3 both set), so the JNZ at 0x007D8563 is taken: the entry
    /// goes to AddBlendGad, never down the direct path, so the actor does not gain the entry's position as stored.
    #[test]
    fn apply_extended_gads_0x007d84a0_a_nan_weight_is_not_applied_directly() {
        let travel = Vec3::new(5.0, 0.0, 0.0);
        let entry = extended(travel, Quat::IDENTITY, Some(f32::NAN));
        let mut placed = Some(standing_at());
        let mut blend = Vec::new();
        cross_twenty(&mut placed, Quat::IDENTITY, &[entry], &mut blend);
        let p = placed.unwrap().position;
        assert!(!near(p, standing_at().position + travel), "{p:?}");
        assert!(blend.is_empty(), "the crossing clears the list");
    }

    /// 0x007D85C9: the direct entries are applied from the list's start to its end, each from where the one before left the
    /// actor, so the second turn multiplies onto the first: `second x first x current` under an unturned stage.
    #[test]
    fn apply_extended_gads_0x007d84a0_direct_entries_apply_in_the_order_they_were_made() {
        let quarter = std::f32::consts::FRAC_PI_2;
        let (about_z, about_x) = (Quat::from_rotation_z(quarter), Quat::from_rotation_x(quarter));
        let first = extended(Vec3::new(1.0, 0.0, 0.0), about_z, None);
        let second = extended(Vec3::new(0.0, 0.0, 2.0), about_x, None);
        let mut placed = Some(Placed {
            position: Vec3::ZERO,
            orientation: Quat::IDENTITY,
        });
        cross_twenty(&mut placed, Quat::IDENTITY, &[first, second], &mut Vec::new());
        let p = placed.unwrap();
        assert!(near(p.position, Vec3::new(1.0, 0.0, 2.0)), "{:?}", p.position);
        assert!(near_turn(p.orientation, about_x * about_z), "{:?}", p.orientation);
        // +x: a quarter about z takes it to +y, then a quarter about x to +z (the other order would leave +y).
        assert!(
            near(p.orientation.rotate(Vec3::X), Vec3::Z),
            "{:?}",
            p.orientation.rotate(Vec3::X)
        );
    }

    /// 0x007D84B7..0x007D84D5 and 0x007D854F: an empty extended list (and an empty blend list) leaves the actor as it stands.
    #[test]
    fn apply_extended_gads_0x007d84a0_an_empty_list_leaves_the_actor() {
        let mut placed = Some(standing_at());
        assert!(!cross_twenty(
            &mut placed,
            Quat::from_rotation_z(1.0),
            &[],
            &mut Vec::new()
        ));
        let p = placed.unwrap();
        assert_eq!(p.position, standing_at().position);
        assert_eq!(p.orientation, standing_at().orientation);
    }

    /// `GetExtendedGadOrientation` (0x007D3A90): with no extended entries the answer is the identity (`UnitW`, 0x007D3A99),
    /// the loop never entered (0x007D3AC4).
    #[test]
    fn get_extended_gad_orientation_of_no_entries_is_the_identity() {
        assert_eq!(get_extended_gad_orientation(&[]), Quat::IDENTITY);
    }

    /// `GetExtendedGadOrientation` (0x007D3A90): only an entry that is direct (word below 0) and sets ApplyFutureGads (+0x20)
    /// is multiplied in (0x007D3B65..0x007D3B74); one without the flag, or a blend one of any weight, even 0, is skipped.
    #[test]
    fn get_extended_gad_orientation_takes_only_direct_entries_with_apply_future_gads() {
        let entry = |weight: Option<f32>, future: bool| Extended {
            position: Vec3::ZERO,
            orientation: Quat::from_rotation_z(0.5),
            weight,
            future,
        };
        assert_eq!(
            get_extended_gad_orientation(&[entry(None, true)]),
            Quat::from_rotation_z(0.5)
        );
        assert_eq!(get_extended_gad_orientation(&[entry(None, false)]), Quat::IDENTITY);
        assert_eq!(get_extended_gad_orientation(&[entry(Some(0.0), true)]), Quat::IDENTITY);
        assert_eq!(get_extended_gad_orientation(&[entry(Some(1.0), true)]), Quat::IDENTITY);
    }

    /// `GetExtendedGadOrientation` (0x007D3A90): in list order, each entry goes on the left of the product,
    /// `Multiply(out, entry, product)` (0x007D3B80), so the later entry's turn is applied after the earlier one's.
    #[test]
    fn get_extended_gad_orientation_puts_each_later_entry_on_the_left() {
        let quarter = std::f32::consts::FRAC_PI_2;
        let entry = |orientation: Quat| Extended {
            position: Vec3::ZERO,
            orientation,
            weight: None,
            future: true,
        };
        let (about_z, about_x) = (Quat::from_rotation_z(quarter), Quat::from_rotation_x(quarter));
        let product = get_extended_gad_orientation(&[entry(about_z), entry(about_x)]);
        assert_eq!(product, about_x * about_z);
        // +x turned a quarter about z is +y; then a quarter about x takes +y to +z.
        assert!(near(product.rotate(Vec3::X), Vec3::Z), "{:?}", product.rotate(Vec3::X));
    }
}

/// Contracts of the cutscene player, through core's public API (the exe's address in each name).
#[cfg(test)]
mod cutscene_tests {

    /// `GetExtendedGadOrientation` (0x007D3A90): an extended entry turns the clips after it only if it sets ApplyFutureGads,
    /// and the later entry goes on the left, `entry x product`; an entry that does not still turns the actor itself.
    #[test]
    fn an_extended_turn_turns_later_clips_only_with_apply_future_gads_and_later_on_the_left() {
        use crate::math::{Quat, Vec3};
        let s = std::f32::consts::FRAC_1_SQRT_2;
        let entry = |turn: Vec3, future: bool| super::Extended {
            position: Vec3::ZERO,
            orientation: Quat::from_xyzw(turn.x * s, turn.y * s, turn.z * s, s),
            weight: None,
            future,
        };
        let yaw = entry(Vec3::Z, true); // 90 degrees about z
        let roll = entry(Vec3::X, true); // 90 degrees about x
        let v = Vec3::X;
        let close = |a: Vec3, b: Vec3| (a - b).length() < 1e-5;
        // Yaw then roll: roll x yaw, so yaw turns x to y, then roll turns y to z.
        assert!(close(
            super::get_extended_gad_orientation(&[yaw, roll]).rotate(v),
            Vec3::Z
        ));
        // Roll then yaw: yaw x roll: roll leaves x, then yaw turns it to y.
        assert!(close(
            super::get_extended_gad_orientation(&[roll, yaw]).rotate(v),
            Vec3::Y
        ));
        // An entry without ApplyFutureGads, or a blend one, is left out of the product.
        let yaw_without = super::Extended { future: false, ..yaw };
        assert!(close(
            super::get_extended_gad_orientation(&[yaw_without, roll]).rotate(v),
            Vec3::X
        ));
        let blended = super::Extended {
            weight: Some(0.5),
            ..yaw
        };
        assert!(close(
            super::get_extended_gad_orientation(&[blended]).rotate(v),
            Vec3::X
        ));
    }
}
