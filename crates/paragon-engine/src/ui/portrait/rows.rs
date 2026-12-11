//! Portrait table and save record settings.

use super::record_camera;
use paragon_core::gui::portrait::{Pose, TAG_PAPERDOLL, static_portrait};
use paragon_data::tables::Tables;

/// The backdrop tint of a creature's row (the Default row's, 1, for the paperdoll: CharGenStartAppearanceScene copies
/// it; 1 for the hero, 0x007F3740).
pub fn tint_of(install: &paragon_assets::Index, tag: &str) -> i32 {
    // The tint is the renderer's row's, which the appearance does not choose: any type will do.
    row_of(install, tag, 0, 0, None).tint
}

/// The portraits table (m2da_base's table 7).
const PORTRAITS_TABLE: i32 = 7;

/// A text cell of the portraits table's row of that ID.
fn portraits_text(install: &paragon_assets::Index, row: i32, column: &str) -> Option<String> {
    install
        .worksheet_cell(PORTRAITS_TABLE, row, column)
        .ok()
        .and_then(|c| c.text().map(str::to_owned))
}

/// A number cell of the portraits table's row of that ID.
fn portraits_number(install: &paragon_assets::Index, row: i32, column: &str) -> Option<f32> {
    install
        .worksheet_cell(PORTRAITS_TABLE, row, column)
        .ok()
        .and_then(|c| c.number())
        .map(|n| n as f32)
}

/// The static portrait of a creature of that appearance type, where the table gives one (Render's override check,
/// [`static_portrait`]).
pub(super) fn override_of(install: &paragon_assets::Index, appearance: i32) -> Option<String> {
    let rows = install.worksheet_rows(PORTRAITS_TABLE).unwrap_or_default();
    static_portrait(
        &rows,
        |r| portraits_number(install, r, "Appearance").map(|a| a as i32),
        |r| portraits_text(install, r, "Override"),
        appearance,
    )
}

/// A creature's portrait pose ([`Pose::of_rows`]) over the install's portraits table, the record's camera Render passes
/// for the hero and the paper creature ([`record_camera`]) where one is kept.
pub(super) fn row_of(
    install: &paragon_assets::Index,
    tag: &str,
    appearance: i32,
    original: i32,
    record: Option<paragon_formats::save::SavedPortrait>,
) -> Pose {
    let rows = install.worksheet_rows(PORTRAITS_TABLE).unwrap_or_default();
    Pose::of_rows(
        rows.len(),
        |index, column| rows.get(index).and_then(|&r| portraits_text(install, r, column)),
        |index, column| rows.get(index).and_then(|&r| portraits_number(install, r, column)),
        tag,
        (appearance, original),
        record.as_ref().map(record_camera),
    )
}

/// The camera the paper creature begins with: the Default row's, which CharGenStartAppearanceScene (0x00739D20) copies
/// into its +0x598 record (0x00739FDB to 0x0073A042), and so the portrait sliders' first values (their getters,
/// 0x007FE900 to 0x007FE9C0, read the record).
pub(crate) fn paper_default(install: &paragon_assets::Index) -> Pose {
    // The paper creature is never forced (`camera_forced`), so its appearance does not choose the row.
    row_of(install, TAG_PAPERDOLL, 0, 0, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GetPortraitMoveLeftRight (0x007FE960) returns the record's left / right move (+0x64) as stored (0x007FE975), not
    /// the value Render gives the camera, which is that move times -1.0 (0x007F49C9): a record's move framed into a
    /// camera reads back with its own sign.
    #[test]
    fn the_move_left_right_slider_reads_the_record_not_the_camera() {
        for h in [0.007, 0.0, -0.02, 65505.0] {
            let record = paragon_formats::save::SavedPortrait {
                position_h: Some(h),
                ..Default::default()
            };
            let mut pose = Pose::DEFAULT;
            pose.x = record_camera(&record).4;
            assert_eq!(pose.x, -h, "the camera takes the move the other way");
            assert_eq!(pose.slider_value(0x35), Some(h));
        }
    }

    /// GetPortraitMoveUpDown (0x007FE980) returns the record's up / down move (+0x68) as stored (0x007FE995): no clamp,
    /// no scale, and unlike left / right no sign change, so a record's move framed into a camera reads back as it was.
    #[test]
    fn the_move_up_down_slider_reads_the_record_as_stored() {
        for v in [0.038, 0.0, -0.02, 65505.0] {
            let record = paragon_formats::save::SavedPortrait {
                position_v: Some(v),
                ..Default::default()
            };
            let mut pose = Pose::DEFAULT;
            pose.z = record_camera(&record).3;
            assert_eq!(pose.z, v);
            assert_eq!(pose.slider_value(0x36), Some(v));
        }
    }

    /// From the record Render passes pitch +0x58, turn +0x5C, distance +0x60, up / down +0x68 and left / right +0x64
    /// times -1.0 (0x007F499E-0x007F4A14), in PlaceCamera's order.
    #[test]
    fn the_record_camera_turns_the_sideways_move_round() {
        let r = paragon_formats::save::SavedPortrait {
            pitch: Some(1.0),
            yaw: Some(2.0),
            tint: Some(3.0),
            expression: Some(4.0),
            distance: Some(5.0),
            position_h: Some(6.0),
            position_v: Some(7.0),
        };
        assert_eq!(record_camera(&r), (1.0, 2.0, 5.0, 7.0, -6.0));
    }
}
