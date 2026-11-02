//! The game's colour grade (da_hsvmatrix, read by lib-agent in play and in the exe, 2026-10-17; read 2026-11-01 too:
//! CCArea::ApplyAreaDataGrade 0x0067AFD0), for the vanilla path: the picture through a colour matrix (HSLMatrix.vsh: the
//! area's brightness times its contrast times a saturation matrix, turned about the grey axis by its hue, plus half of one
//! less the contrast) and then each channel through the area's own curve (HSLMatrix.psh; `cc_<area>.dds`, 256 by 1, a curve
//! a channel). Both come from the area's row of areadata.gda, found by its AREA_ID (an area gives its own; PARAGON_AREA_ID gives it when a level is shown alone). The effect itself is a
//! program as the others are (frame.rs); this is its row and its matrix. Where it sits in the frame: frame_space.rs.
//!
//! The enhanced path has Bevy's tonemapping and grading in its place.

use bevy::prelude::*;
pub(crate) use daolib_sys::AreaGrade;
use daolib_sys::Index;

/// The matrix HSLMatrix.vsh makes of an area's values: brightness times contrast times the
/// saturation matrix over Rec. 709's luma (its c4: 0.2125, 0.7154, 0.0721), turned about the grey
/// axis by the hue; each row's offset half of one less the contrast.
pub(crate) fn matrix(grade: &AreaGrade) -> [Vec4; 3] {
    let luma = Vec3::new(0.2125, 0.7154, 0.0721);
    let s = grade.saturation;
    let k = grade.brightness * grade.contrast;
    let saturate = Mat3::from_cols(
        luma * (1.0 - s) + Vec3::X * s,
        luma * (1.0 - s) + Vec3::Y * s,
        luma * (1.0 - s) + Vec3::Z * s,
    )
    .transpose();
    // A turn about (1, 1, 1): the matrix of the vertex shader's r5 terms, its rows (a, c, b),
    // (b, a, c), (c, b, a). Checked against the Fade's (areadata row 62, hue 4: lib-agent-2's R' =
    // 0.8741R + 0.1657G - 0.0198B - 0.01, dev/FRAME_EFFECTS.md), which the other order turned the
    // wrong way.
    let (sin, cos) = grade.hue.to_radians().sin_cos();
    let (a, third) = (cos + (1.0 - cos) / 3.0, (1.0 - cos) / 3.0);
    let (b, c) = (third - sin / 3f32.sqrt(), third + sin / 3f32.sqrt());
    let turn = Mat3::from_cols(Vec3::new(a, b, c), Vec3::new(c, a, b), Vec3::new(b, c, a));
    let m = turn * saturate * k;
    let offset = 0.5 * (1.0 - grade.contrast);
    [
        m.row(0).extend(offset),
        m.row(1).extend(offset),
        m.row(2).extend(offset),
    ]
}

/// The row of the area whose AREA_ID is given.
pub fn of_area(install: &Index, area: i32) -> daolib_sys::Result<AreaGrade> {
    let grade = install.area_grade(area)?;
    // Read before Bevy's logger starts, so to stderr.
    eprintln!(
        "area {area}'s grade: curve {:?}, brightness {}, contrast {}, hue {}, saturation {}",
        grade.curve, grade.brightness, grade.contrast, grade.hue, grade.saturation
    );
    Ok(grade)
}

/// The area's row; none where no area is known.
#[derive(Resource, Clone, Default)]
pub struct AreaGradeSetting(pub Option<AreaGrade>);

#[cfg(test)]
mod tests {
    use super::*;

    /// The Fade's matrix (areadata row 62) as lib-agent-2 worked it out from HSLMatrix.vsh
    /// (DAOLib dev/FRAME_EFFECTS.md).
    #[test]
    fn the_fades_matrix() {
        let grade = AreaGrade {
            curve: String::new(),
            brightness: 1.0,
            contrast: 1.02,
            hue: 4.0,
            saturation: 0.82,
        };
        let game = [
            [0.8741, 0.1657, -0.0198, -0.01],
            [0.0060, 0.9664, 0.0476, -0.01],
            [0.0734, 0.0983, 0.8483, -0.01],
        ];
        for (row, want) in matrix(&grade).iter().zip(game) {
            assert!(row.abs_diff_eq(Vec4::from_array(want), 1e-4), "{row} against {want:?}");
        }
    }
}
