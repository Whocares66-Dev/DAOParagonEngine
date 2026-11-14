//! The portraits' and the paperdoll's rules: which portrait is a picture of the install and which is drawn, the expression
//! a portrait holds, and how the paperdoll's camera frames its subject. The app's ui/portrait.rs and ui/paperdoll.rs keep the
//! cameras, the render targets and the tables' reads.

/// The camera's vertical view in degrees outside character creation (`s_fovOutsideChargen` 0x00C0FD78).
pub const FOV: f32 = 40.0;

/// The margin over the distance that fits the subject (`s_fitMargin` 0x00C0FD64).
pub const FIT_MARGIN: f32 = 1.1;

/// The subject's height is the appearance's `Height` times this (`UpdateCamera` 0x007B38A0, the double at 0x00AFEDB0, FMUL at 0x007B3C36).
pub const SUBJECT_SCALE: f32 = 1.1;

/// Half, the double at 0x00AE70F8 (the subject's half height, the view's half angle).
pub const HALF: f32 = 0.5;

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
    let half = subject * HALF;
    Framing {
        half,
        offset,
        distance: half / (FOV.to_radians() * HALF).tan() * FIT_MARGIN,
    }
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

    /// `UpdateCamera` 0x007B38A0: the camera stands back by half the subject over the tangent of half the field of view, times the fit.
    #[test]
    fn the_distance_fits_half_the_subject_in_half_the_view() {
        let f = framing(DEFAULT_APPEARANCE_HEIGHT, false, false);
        assert_eq!(f.half, DEFAULT_APPEARANCE_HEIGHT * SUBJECT_SCALE * HALF);
        // Half the view's angle seen from the distance spans half the subject over the fit.
        assert!(((FOV.to_radians() * HALF).tan() * f.distance - f.half * FIT_MARGIN).abs() < TOLERANCE);
        assert_eq!(f.offset, 0.0);
    }

    /// Shale and appearance type 0xE have subject heights of their own, and Shale's look point is lowered.
    #[test]
    fn shale_and_the_tall_type_take_their_own_subjects() {
        let shale = framing(DEFAULT_APPEARANCE_HEIGHT, true, false);
        assert_eq!((shale.half, shale.offset), (SHALE_SUBJECT_HEIGHT * HALF, SHALE_OFFSET));
        let tall = framing(DEFAULT_APPEARANCE_HEIGHT, false, true);
        assert_eq!((tall.half, tall.offset), (TYPE_E_SUBJECT_HEIGHT * HALF, 0.0));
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
