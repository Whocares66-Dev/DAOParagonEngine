//! The portraits' and the paperdoll's rules: which portrait is a picture of the install and which is drawn, the expression
//! a portrait holds, and how the paperdoll's camera frames its subject. The app's ui/portrait.rs and ui/paperdoll.rs keep the
//! cameras, the render targets and the tables' reads.

use super::tree::Tree;
use crate::math::angle::degrees_to_radians;

/// The camera's vertical view in degrees outside character creation (`s_fovOutsideChargen` 0x00C0FD78).
pub const FOV: f32 = 40.0;

/// The margin over the distance that fits the subject (`s_fitMargin` 0x00C0FD64).
pub const FIT_MARGIN: f32 = 1.1;

/// The subject's height is the appearance's `Height` times this (`UpdateCamera` 0x007B38A0, the double at 0x00AFEDB0, FMUL at 0x007B3C36).
pub const SUBJECT_SCALE: f32 = 1.1;

/// Shale's subject height (`s_shaleSubjectHeight` 0x00B219C0).
pub const SHALE_SUBJECT_HEIGHT: f32 = 2.1;

/// The offset the look point takes for Shale (0x00B0839C).
pub const SHALE_OFFSET: f32 = -0.1;

/// The subject height of appearance type 0xE (0x00B219BC).
pub const TYPE_E_SUBJECT_HEIGHT: f32 = 3.8;

/// What `GUIPaperdoll::UpdateCamera` (0x007B38A0, preset 0, outside creation) works out of the subject: half its height (the look
/// point's height over the feet), the look point's own offset, and the camera's distance from it: half the height over the
/// tangent of half the field of view, times the fit margin. The model's bounding box (`GetWorldBoundingBoxCorners`
/// 0x00543010, whose half width the engine adds to the distance) is not used: a character's gives none, as the running game's
/// inventory shows (the figure fills 85% of the window, which the formula without the box gives).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Framing {
    pub half: f32,
    pub offset: f32,
    pub distance: f32,
}

pub fn framing(appearance_height: f32, shale: bool, type_e: bool) -> Framing {
    let (subject, offset) = if shale {
        (SHALE_SUBJECT_HEIGHT, SHALE_OFFSET)
    } else if type_e {
        (TYPE_E_SUBJECT_HEIGHT, 0.0)
    } else {
        (appearance_height * SUBJECT_SCALE, 0.0)
    };
    let half = subject * 0.5;
    Framing {
        half,
        offset,
        distance: fit_distance(half, FOV),
    }
}

/// The distance that fits half a subject's height in a vertical view of `fov` degrees (`UpdateCamera` 0x007B38A0): the
/// view is made radians there, by the double at 0x00AF14C0 (`FMUL` at 0x007B3CB5), and halved (the double 0.5 at
/// 0x00AE70F8); the half height over that angle's tangent, times the fit margin (`FMUL` by `s_fitMargin` at 0x007B3CE5).
pub fn fit_distance(half: f32, fov: f32) -> f32 {
    half / (degrees_to_radians(fov) * 0.5).tan() * FIT_MARGIN
}

/// The paper creature's portrait settings the appearance page's portrait sliders have moved (0x32 to 0x39): the values the
/// movie wrote, as `GUIPaperdoll::SetPortrait*` store them in the creature's +0x598 record (LookUpDown 0x007FF310, TurnLeftRight
/// 0x007FF350, CameraDistance 0x007FF390, MoveLeftRight 0x007FF3D0, MoveUpDown 0x007FF410, Background 0x007FF450, Expression
/// 0x007FF4E0), each ending in `CCCreature::RenderPortrait`. The Background setter also writes the party hero's own
/// record (0x007FF450): [`background_set`].
pub fn paper_moves(tree: &Tree) -> Vec<(u8, f32)> {
    super::panels::appearance::moved(&tree.appearance.sliders, &tree.written)
        .into_iter()
        .filter(|(id, _)| (FIRST_PORTRAIT_SLIDER..=LAST_PORTRAIT_SLIDER).contains(id))
        .collect()
}

/// The first and the last of the appearance page's portrait sliders' ids (Look Up / Down, 0x32, to Expression, 0x39).
const FIRST_PORTRAIT_SLIDER: u8 = 0x32;
const LAST_PORTRAIT_SLIDER: u8 = 0x39;

/// The message a set of the Background slider sends the world, with the value: there
/// `GUIPaperdoll::SetPortraitBackground` (0x007FF450) puts it in the party hero's record
/// ([`crate::chargen::set_portrait_background`]), the paper creature's being the slider's own value.
pub const BACKGROUND_SET: &str = "GUICharGen.PortraitBackground";

/// The value the movie sets at `path` where that is the Background slider's (`GUICharGen.AppearanceSliders.<n>.Value` of
/// the slider 0x38): what its setter, `GUIPaperdoll::SetPortraitBackground` (0x007FF450), is called with, at each set and
/// not only a changed one.
pub fn background_set(tree: &Tree, path: &str, value: &str) -> Option<f32> {
    let at: usize = path
        .strip_prefix("GUICharGen.AppearanceSliders.")?
        .strip_suffix(".Value")?
        .parse()
        .ok()?;
    (tree.appearance.sliders.get(at)?.id == BACKGROUND_SLIDER)
        .then(|| value.parse().ok())
        .flatten()
}

/// The backdrop a party member's portrait shows (`PortraitProperties.PortraitTint`, its record's +0x6C): what
/// `SetPortraitBackground` (0x007FF450) wrote the hero's record, else its row's (`ReadPortraitRow` 0x007F3740).
pub fn member_tint(background: Option<f32>, row: impl FnOnce() -> i32) -> i32 {
    background.map_or_else(row, |b| b.round() as i32)
}

/// The row index Render's static-portrait search starts at: `MOV EBP, 0x1` (0x007F47A7), so row 0 is never examined.
pub const OVERRIDE_START_INDEX: usize = 1;

/// A creature's static portrait, the override check of `PortraitRenderer::Render` (0x007F46E0, 0x007F4775-0x007F4803): the
/// first of the table's rows from index 1 (`EBP = 1`, 0x007F47A7) whose Appearance is the creature's appearance type (+0x58,
/// 0x007F47D4) gives its Override (0x007F47FC), and a non-empty one is the portrait (0x007F47FE). The search stops at that
/// row whatever its Override, and no appearance type is left out.
pub fn static_portrait<R: Copy>(
    rows: &[R],
    appearance_of: impl Fn(R) -> Option<i32>,
    override_of: impl Fn(R) -> Option<String>,
    appearance: i32,
) -> Option<String> {
    rows.iter()
        .skip(OVERRIDE_START_INDEX)
        .copied()
        .find(|&r| appearance_of(r) == Some(appearance))
        .and_then(override_of)
        .filter(|o| !o.is_empty())
}

/// The portrait expression clip of a male figure: anim_base 677 (`MOV EBP, 0x2A5`, 0x007F48D3).
pub const EXPRESSION_CLIP_MALE: i32 = 0x2A5;

/// The portrait expression clip of a female figure (gender 2): anim_base 678 (`MOV EBP, 0x2A6`, 0x007F48E1).
pub const EXPRESSION_CLIP_FEMALE: i32 = 0x2A6;

/// The gender byte that takes the female clip (`CMP AL, 0x2`, 0x007F48DD).
pub const GENDER_FEMALE: i32 = 2;

/// The expression clip Render (0x007F46E0) poses a figure of `gender` by (0x007F48D3-0x007F48E1): the female one for gender 2,
/// the male one for any other.
pub fn expression_clip(gender: i32) -> i32 {
    if gender == GENDER_FEMALE {
        EXPRESSION_CLIP_FEMALE
    } else {
        EXPRESSION_CLIP_MALE
    }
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

/// The height `SizeFromAprBase` (0x00748A40) starts from where the apr_base row has none: 0x3FE66666.
pub const DEFAULT_APPEARANCE_HEIGHT: f32 = 1.8;

#[cfg(test)]
mod tests {
    use super::*;

    fn slider(id: u8, value: f32) -> crate::panels::appearance::Slider {
        crate::panels::appearance::Slider {
            id,
            name: String::new(),
            group: 8,
            value,
            stored: value,
            min: 1.0,
            max: 20.0,
            integral: true,
        }
    }

    /// The Background slider's setter (0x007FF450) runs at each set of that slider's value, with the value set, and for no
    /// other slider or path: the slider is the one added with id 0x38 (0x0073A438), wherever it stands in the list.
    #[test]
    fn a_set_of_the_background_slider_is_its_setters_call() {
        let mut tree = Tree::default();
        tree.appearance.sliders = vec![slider(0x39, 0.0), slider(BACKGROUND_SLIDER, 1.0)];
        assert_eq!(
            background_set(&tree, "GUICharGen.AppearanceSliders.1.Value", "4"),
            Some(4.0)
        );
        assert_eq!(
            background_set(&tree, "GUICharGen.AppearanceSliders.1.Value", "1"),
            Some(1.0),
            "a set of the value it stands at is a call too"
        );
        assert_eq!(background_set(&tree, "GUICharGen.AppearanceSliders.0.Value", "4"), None);
        assert_eq!(background_set(&tree, "GUICharGen.AppearanceSliders.2.Value", "4"), None);
        assert_eq!(background_set(&tree, "GUICharGen.AppearanceSliders.1.Min", "4"), None);
        assert_eq!(background_set(&tree, "GUI.TooltipText", "4"), None);
    }

    /// The hero's portrait shows the backdrop SetPortraitBackground (0x007FF450) wrote its record (0x007FF4D5) in place of
    /// its row's; a creature whose record the setter never wrote shows its row's (ReadPortraitRow 0x007F3740).
    #[test]
    fn a_written_backdrop_is_the_one_the_portrait_shows() {
        assert_eq!(member_tint(Some(12.0), || 1), 12);
        assert_eq!(member_tint(Some(1.0), || 17), 1);
        assert_eq!(member_tint(None, || 17), 17);
    }

    /// `UpdateCamera` (0x007B38A0) makes the view radians by the double at 0x00AF14C0 (0x007B3CB5) and halves it: the
    /// distance is the half height over that tangent, times the fit margin.
    #[test]
    fn the_fit_distance_is_the_half_height_over_the_half_views_tangent_times_the_margin() {
        let half_view = (f64::from(FOV) * crate::math::angle::RADIANS_PER_DEGREE * 0.5).tan() as f32;
        let d = fit_distance(1.0, FOV);
        assert!((d - FIT_MARGIN / half_view).abs() < 1e-5, "{d}");
        assert_eq!(framing(2.0, false, false).distance, fit_distance(1.1, FOV));
    }

    /// `UpdateCamera` 0x007B38A0: the camera stands back by half the subject over the tangent of half the field of view, times the fit.
    #[test]
    fn the_distance_fits_half_the_subject_in_half_the_view() {
        let f = framing(DEFAULT_APPEARANCE_HEIGHT, false, false);
        assert_eq!(f.half, DEFAULT_APPEARANCE_HEIGHT * SUBJECT_SCALE * 0.5);
        // Half the view's angle seen from the distance spans half the subject over the fit.
        assert!(((FOV.to_radians() * 0.5).tan() * f.distance - f.half * FIT_MARGIN).abs() < TOLERANCE);
        assert_eq!(f.offset, 0.0);
    }

    /// Shale and appearance type 0xE have subject heights of their own, and Shale's look point is lowered.
    #[test]
    fn shale_and_the_tall_type_take_their_own_subjects() {
        let shale = framing(DEFAULT_APPEARANCE_HEIGHT, true, false);
        assert_eq!((shale.half, shale.offset), (SHALE_SUBJECT_HEIGHT * 0.5, SHALE_OFFSET));
        let tall = framing(DEFAULT_APPEARANCE_HEIGHT, false, true);
        assert_eq!((tall.half, tall.offset), (TYPE_E_SUBJECT_HEIGHT * 0.5, 0.0));
        assert!(tall.distance > shale.distance);
    }

    /// Render (0x007F46E0) searches the portraits table from row index 1 (0x007F47A7): row 0 is never examined, even when its
    /// Appearance is the creature's.
    #[test]
    fn the_static_portrait_search_never_reads_row_0() {
        let (rows, app, over) = table(&[(Some(30), "portrait_bear"), (None, ""), (Some(31), "portrait_wolf")]);
        assert_eq!(static_portrait(&rows, &app, &over, 30), None);
        assert_eq!(
            static_portrait(&rows, &app, &over, 31).as_deref(),
            Some("portrait_wolf")
        );
        // A table of one row has nothing from index 1 on (`CMP EBX, EBP`, `JLE`, 0x007F47AC).
        let (rows, app, over) = table(&[(Some(30), "portrait_bear")]);
        assert_eq!(static_portrait(&rows, &app, &over, 30), None);
    }

    /// Render stops at the first row whose Appearance matches (0x007F47DF), and reads only that row's Override: a later
    /// matching row with an Override is not reached when the first match's is empty.
    #[test]
    fn the_first_matching_row_settles_the_static_portrait() {
        let (rows, app, over) = table(&[(None, ""), (Some(30), "first"), (Some(30), "second")]);
        assert_eq!(static_portrait(&rows, &app, &over, 30).as_deref(), Some("first"));
        let (rows, app, over) = table(&[(None, ""), (Some(30), ""), (Some(30), "second")]);
        assert_eq!(static_portrait(&rows, &app, &over, 30), None);
    }

    /// A non-empty Override is the creature's portrait and nothing is rendered (0x007F47FE-0x007F4847).
    #[test]
    fn a_non_empty_override_is_the_portrait() {
        let (rows, app, over) = table(&[(None, ""), (Some(12), "portrait_09")]);
        assert_eq!(static_portrait(&rows, &app, &over, 12).as_deref(), Some("portrait_09"));
    }

    /// No row of the appearance, or a matching row's empty Override, leaves the creature to be rendered (0x007F4803 to
    /// 0x007F485D).
    #[test]
    fn no_override_falls_through_to_the_render() {
        let (rows, app, over) = table(&[(None, ""), (Some(12), ""), (Some(13), "portrait_09")]);
        assert_eq!(static_portrait(&rows, &app, &over, 12), None);
        assert_eq!(static_portrait(&rows, &app, &over, 14), None);
        let none: Vec<usize> = Vec::new();
        assert_eq!(static_portrait(&none, &app, &over, 12), None);
    }

    /// Appearance type 0 is searched like any other (0x007F47D4-0x007F47DB compare the cell with the type alone).
    #[test]
    fn appearance_0_is_searched_like_any_other() {
        let (rows, app, over) = table(&[(None, ""), (Some(0), "portrait_00")]);
        assert_eq!(static_portrait(&rows, &app, &over, 0).as_deref(), Some("portrait_00"));
    }

    /// A row whose Appearance cell read (slot +0x48, 0x007F47C2) does not return 1 is passed over (`CMP AL, 0x1`, `JNZ`,
    /// 0x007F47C4), and the search goes on to the next row.
    #[test]
    fn a_row_with_no_appearance_never_matches() {
        let (rows, app, over) = table(&[(None, ""), (None, "portrait_x"), (Some(5), "portrait_05")]);
        assert_eq!(static_portrait(&rows, &app, &over, 5).as_deref(), Some("portrait_05"));
    }

    /// Render poses a figure by anim_base 678 for gender 2 and 677 for any other (0x007F48D3-0x007F48E1).
    #[test]
    fn the_expression_clip_follows_the_gender() {
        assert_eq!(expression_clip(GENDER_FEMALE), EXPRESSION_CLIP_FEMALE);
        assert_eq!(EXPRESSION_CLIP_FEMALE, 678);
        assert_eq!(expression_clip(1), EXPRESSION_CLIP_MALE);
        assert_eq!(EXPRESSION_CLIP_MALE, 677);
        assert_eq!(expression_clip(0), EXPRESSION_CLIP_MALE);
        assert_eq!(expression_clip(3), EXPRESSION_CLIP_MALE);
    }

    /// Fixture: how far a float round trip may be from its value.
    const TOLERANCE: f32 = f32::EPSILON * 64.0;

    /// A table of rows (appearance, override), each row its own index.
    fn table(
        rows: &[(Option<i32>, &str)],
    ) -> (
        Vec<usize>,
        impl Fn(usize) -> Option<i32>,
        impl Fn(usize) -> Option<String>,
    ) {
        let appearances: Vec<Option<i32>> = rows.iter().map(|r| r.0).collect();
        let overrides: Vec<String> = rows.iter().map(|r| r.1.to_owned()).collect();
        (
            (0..rows.len()).collect(),
            move |r| appearances[r],
            move |r| Some(overrides[r].clone()),
        )
    }
}
