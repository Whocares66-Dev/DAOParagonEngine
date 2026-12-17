use crate::gui::GameMode;

/// `GUIFloatyLayer::s_depthNear` (0x00C00B1C): the depth, in metres, to which a floaty keeps [`FLOATY_SCALE_NEAR`].
const FLOATY_DEPTH_NEAR: f32 = 5.0;
/// `GUIFloatyLayer::s_depthFar` (0x00C00B24): the depth, in metres, from which a floaty has [`FLOATY_SCALE_FAR`].
const FLOATY_DEPTH_FAR: f32 = 30.0;
/// `GUIFloatyLayer::s_scaleNear` (0x00C00B18): a near floaty's scale, full size.
const FLOATY_SCALE_NEAR: f32 = 1.0;
/// `GUIFloatyLayer::s_scaleFar` (0x00C00B20): a far floaty's scale, two thirds (0x3F2AAAAB).
const FLOATY_SCALE_FAR: f32 = 2.0 / 3.0;

/// `CalcDistanceScale` (0x0063BFA0): `Math::InverseLerp` (0x0063BF80) of the depth over [`FLOATY_DEPTH_NEAR`] to
/// [`FLOATY_DEPTH_FAR`], clamped to 0..1 (0 at or below 0, 1 at or above 1), then `Math::Lerp` (0x0063BF60) from
/// [`FLOATY_SCALE_NEAR`] to [`FLOATY_SCALE_FAR`]: full size to 5 m, two thirds from 30 m, linear between.
pub fn distance_scale(depth: f32) -> f32 {
    let t = ((depth - FLOATY_DEPTH_NEAR) / (FLOATY_DEPTH_FAR - FLOATY_DEPTH_NEAR)).clamp(0.0, 1.0);
    FLOATY_SCALE_NEAR + t * (FLOATY_SCALE_FAR - FLOATY_SCALE_NEAR)
}

/// `CalcNearScale` (0x0063C020), the alpha: from 1 at 2 m to 1 at 7 m, always 1.
pub fn near_alpha(_depth: f32) -> f32 {
    1.0
}

/// A creature's height as slot 0x1B0 gives it (`CCCreature::GetHeight` 0x006A1A30 returns the appearance's +0x64 while
/// it has an appearance object): the apr_base cell `CAppearance::SizeFromAprBase` (0x00748A40) passed to `SetHeight`
/// (0x007484E0), a found 0 too (`CRules::GetFloat` leaves the preset only for a missing cell), else the preset
/// [`APPEARANCE_HEIGHT`]. The node `head` of that function (its 1.75 default at 0x00B0F44C) is for a creature with no
/// appearance object, which a creature in the world always has.
pub fn creature_height(cell: Option<f32>) -> f32 {
    cell.unwrap_or(APPEARANCE_HEIGHT)
}

/// `OffscreenIndicatorFloaty::Update` (0x00765210): the arrow's type is 0 for a creature in the party (its in-party
/// byte, 0x00765290), 1 for any other.
pub const ARROW_PARTY: i32 = 0;

/// 0x007652DE.
pub const ARROW_OTHER: i32 = 1;

/// `OffscreenIndicatorFloaty::Update` (0x00765210, 0x00765283-0x007652E6): a creature's arrow's type, and whether it
/// shows. It shows only in combat (`GetGameMode` 1), and a party member's only with the tactical camera too (the
/// explore controller's slot 0x3C, 0x0076EF50: its +0x90). Only the controlled creature's area is considered.
/// No visible byte is read (0x00765255-0x007652E6), so a hidden creature still gets its arrow.
pub fn arrow_kind_and_shows(party: bool, mode: GameMode, tactical: bool, same_area: bool) -> (i32, bool) {
    let combat = same_area && mode == GameMode::Combat;
    if party {
        (ARROW_PARTY, combat && tactical)
    } else {
        (ARROW_OTHER, combat)
    }
}

/// The icon `CCObject::UpdatePlotMarker` (0x006979A0) gives an object: none unless it is in the world (+0x1AC,
/// 0x006979E0), PlotAssist is on (0x00697A05) and it is not in the party (0x00697A2C); then `PlotDestination` for a
/// destination (+0x259, 0x00697A2E), else `PlotGiver` for a giver (+0x25A, 0x00697A3D).
pub fn plot_icon(in_world: bool, plot_assist: bool, in_party: bool, destination: bool, giver: bool) -> &'static str {
    if !(in_world && plot_assist && !in_party) {
        ""
    } else if destination {
        "PlotDestination"
    } else if giver {
        "PlotGiver"
    } else {
        ""
    }
}

/// The height `CAppearance::SizeFromAprBase` (0x00748A40) starts from, the float 0x3FE66666 it passes to `SetHeight`
/// when the apr_base row has no Height cell.
pub const APPEARANCE_HEIGHT: f32 = 1.8;

#[cfg(test)]
mod tests {
    use super::*;

    /// CalcDistanceScale (0x0063BFA0) clamps to full size through 5 m and to two thirds
    /// (0x3F2AAAAB) from 30 m. Intermediate depths interpolate linearly.
    #[test]
    fn the_scale_falls_from_full_size_to_two_thirds_between_the_depths() {
        let far = f32::from_bits(0x3F2A_AAAB);
        for depth in [-3.0, 0.0, 2.0, 5.0] {
            assert_eq!(distance_scale(depth), 1.0, "{depth}");
        }
        for depth in [30.0, 90.0, 1000.0] {
            assert_eq!(distance_scale(depth), far, "{depth}");
        }
        for (depth, expected) in [(10.0, 14.0 / 15.0), (17.5, 5.0 / 6.0), (25.0, 11.0 / 15.0)] {
            assert!((distance_scale(depth) - expected).abs() < 1e-6, "{depth}");
        }
        let mut last = f32::INFINITY;
        for step in -10..=100 {
            let s = distance_scale(step as f32 * 0.5);
            assert!(s <= last);
            assert!((far..=1.0).contains(&s));
            last = s;
        }
    }

    /// 0x0063C020: t clamped to 0..1 over 2 m to 7 m, then lerped from s_valueNear 1 to s_valueFar 1: the alpha is 1
    /// inside 2 m, between, at the ends and beyond 7 m.
    #[test]
    fn the_near_alpha_is_always_one() {
        for depth in [-1.0, 0.0, 1.0, 2.0, 3.5, 4.5, 7.0, 30.0, 1000.0] {
            assert_eq!(near_alpha(depth), 1.0);
        }
    }

    /// OffscreenIndicatorFloaty::Update (0x00765210) shows the party's type 0 only
    /// in tactical combat. Other creatures get type 1 throughout combat.
    #[test]
    fn offscreen_indicator_floaty_update_0x00765210_the_type_and_when_the_arrow_shows() {
        for mode in [
            GameMode::Invalid,
            GameMode::Explore,
            GameMode::Dead,
            GameMode::Gui,
            GameMode::Dialog,
            GameMode::Cutscene,
            GameMode::PartyPicker,
        ] {
            for tactical in [false, true] {
                assert_eq!(
                    arrow_kind_and_shows(true, mode, tactical, true),
                    (0, false),
                    "{mode:?} {tactical}"
                );
                assert_eq!(
                    arrow_kind_and_shows(false, mode, tactical, true),
                    (1, false),
                    "{mode:?} {tactical}"
                );
            }
        }
        assert_eq!(arrow_kind_and_shows(true, GameMode::Combat, false, true), (0, false));
        assert_eq!(arrow_kind_and_shows(true, GameMode::Combat, true, true), (0, true));
        for tactical in [false, true] {
            assert_eq!(arrow_kind_and_shows(false, GameMode::Combat, tactical, true), (1, true));
        }
    }

    /// 0x006979E0-0x00697A44: none out of the world, with PlotAssist off or in the party; else a destination's
    /// `PlotDestination` over a giver's `PlotGiver`; neither none.
    #[test]
    fn on_show_0x00725200_a_destination_wins_over_a_giver() {
        assert_eq!(plot_icon(true, true, false, true, true), "PlotDestination");
        assert_eq!(plot_icon(true, true, false, true, false), "PlotDestination");
        assert_eq!(plot_icon(true, true, false, false, true), "PlotGiver");
        assert_eq!(plot_icon(true, true, false, false, false), "");
        assert_eq!(plot_icon(false, true, false, true, true), "", "not in the world");
        assert_eq!(plot_icon(true, false, false, true, true), "", "PlotAssist off");
        assert_eq!(plot_icon(true, true, true, true, true), "", "in the party");
    }

    /// `CAppearance::SizeFromAprBase` 0x00748A40 (the call at 0x00748AAA): a Height cell of 0 is stored as it is, so
    /// the height is 0; only a missing cell leaves the preset 1.8 (0x3FE66666) that `SetHeight` is given.
    #[test]
    fn size_from_apr_base_0x00748a40_a_found_zero_height_stands() {
        assert_eq!(creature_height(Some(0.0)), 0.0);
        assert_eq!(creature_height(None), 1.8);
    }
}
