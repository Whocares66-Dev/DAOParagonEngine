/// A movie's time scale as it is made (`GuiMovie::GuiMovie` 0x0051A040: `FLD1` at 0x0051A096 stored to +0x30 at
/// 0x0051A09C): its playback at real speed.
pub const GUI_MOVIE_TIME_SCALE: f32 = 1.0;

/// The most a movie's time scale is set to (the float at 0x00AE7308, compared at 0x005184E7).
pub(super) const GUI_MOVIE_MAX_TIME_SCALE: f32 = 5.0;

/// `GuiMovie::SetTimeScale` 0x005184E0: the scale is stored (+0x30, 0x005184E4), then where it is above 5.0 (`FCOM` of
/// the limit with it: C0 alone, 0x005184F6) the limit is stored over it (0x005184F8). Anything else stays as given: a
/// scale of 5.0 or under, 0 and negatives included, and a NaN (unordered, C0 and C2 both set, the jump taken).
pub(super) fn gui_movie_set_time_scale(scale: f32) -> f32 {
    if scale > GUI_MOVIE_MAX_TIME_SCALE {
        GUI_MOVIE_MAX_TIME_SCALE
    } else {
        scale
    }
}

/// `GuiFSCommand::SetTimeScale` 0x0051BEE0, a movie's "<scale>": the whole argument made a wide string (0x0051BF1C) and
/// read by `ForScript_StringToFloat` (0x0051BF2D, [`wcstod_f32`](crate::scripting::strings::wcstod_f32): a number then
/// junk is the number, no number is 0), the movie's scale set to it ([`gui_movie_set_time_scale`], 0x0051BF38). The
/// movie's step runs its dt times the scale (`MovieRecord::Step` 0x0051ADA0, `FMUL` at 0x0051AE26).
pub fn gui_fs_command_set_time_scale(args: &str) -> f32 {
    gui_movie_set_time_scale(crate::scripting::strings::wcstod_f32(args))
}

/// `GuiFSCommand::StopMovie` 0x0051CBF0, a movie's "<movie name>": the name the posted `StopMovieMessage` carries
/// (`StopMovieMessage::StopMovieMessage` 0x0051B130 copies it, 0x0051CC68), which the manager's handler finds the movie
/// by, exactly ([`handle_message_stop_movie_message`](crate::gui::views::handle_message_stop_movie_message)). The whole
/// argument is made a wide string (0x0051CC2C), not trimmed, its case and any extension kept; where it is empty (its
/// length 0, `CMP` at 0x0051CC31) the sending movie's own name (`movie`, the first argument) is assigned over it
/// (0x0051CC45). The message is always posted (`Messages::Post` to the Scaleform manager, 0x0051CC7E).
pub fn gui_fs_command_stop_movie<'a>(movie: &'a str, args: &'a str) -> &'a str {
    if args.is_empty() { movie } else { args }
}

/// How many `AdvanceFrame`s a movie is stepped by: its count (`GuiMovie` +0x104) is compared with 2 (`CMP` at
/// 0x0051CCE5) and the step taken only below it (`JGE` at 0x0051CCEC).
const GUI_MOVIE_MAX_ADVANCE_FRAMES: i32 = 2;

/// The time an `AdvanceFrame` steps its movie by: `FLDZ` at 0x0051CCFA, passed as the view's `Advance` delta (slot
/// +0x78, 0x0051CD11, its catch-up count the 0 pushed at 0x0051CD03).
pub(super) const GUI_FS_COMMAND_ADVANCE_FRAME_DT: f32 = 0.0;

/// `GuiFSCommand::AdvanceFrame` 0x0051CCC0, a movie's (its argument unread): while the movie's count of them
/// (`advanced`, `GuiMovie` +0x104, 0 as the movie is made, `GuiMovie::GuiMovie` 0x0051A186) is under 2, the movie's
/// view (`GuiMovie::GetMovieView` 0x00510FA0) is advanced by no time ([`GUI_FS_COMMAND_ADVANCE_FRAME_DT`], slot +0x78)
/// and the count goes up by one (0x0051CD2F); from the third on, nothing. The time to step the movie by, none for no
/// step.
pub fn gui_fs_command_advance_frame(advanced: &mut i32) -> Option<f32> {
    if *advanced >= GUI_MOVIE_MAX_ADVANCE_FRAMES {
        return None;
    }
    *advanced += 1;
    Some(GUI_FS_COMMAND_ADVANCE_FRAME_DT)
}

/// `GUI::MovieRecord::Step` 0x0051ADA0: the time a movie is advanced by, the frame's dt times the movie's time scale
/// (`FLD` of +0x30 at 0x0051AE23, `FMUL` at 0x0051AE26), stored as a float (0x0051AE35).
pub fn movie_record_step_dt(dt: f32, time_scale: f32) -> f32 {
    time_scale * dt
}

/// The kind of hit test `MoviesUnderPoint` asks of a movie's view: 3, `GFxMovie::HitTest_ShapesNoInvisible`, a visible
/// shape at the point (the PUSH at 0x00515603).
pub(super) const MOVIES_UNDER_POINT_HIT_TEST: u32 = 3;

/// `GUI::ScaleformManager::MoviesUnderPoint` 0x00515560: the movies of the manager's set (+0x70, walked in its order by
/// `DefaultSet::Begin` 0x006AD480 and `Next` 0x006AD4D0) that are active (the record's byte +0x28, 0x005155D7) and
/// whose view, asked `HitTest(x, y, MOVIES_UNDER_POINT_HIT_TEST)` (slot +0xA4, 0x00515621), has a shape at `point`,
/// appended to `out` (0x0051564C) in that order; `out` is not emptied first. `active[i]` is whether movie `i` is active
/// and has a view; an inactive one is not asked. `hit_test` is the view's answer for movie `i` at the point, given as
/// the exe's ints.
pub fn movies_under_point(
    point: (i32, i32),
    active: &[bool],
    out: &mut Vec<usize>,
    mut hit_test: impl FnMut(usize, (i32, i32), u32) -> bool,
) {
    for (i, _) in active.iter().enumerate().filter(|(_, a)| **a) {
        if hit_test(i, point, MOVIES_UNDER_POINT_HIT_TEST) {
            out.push(i);
        }
    }
}
