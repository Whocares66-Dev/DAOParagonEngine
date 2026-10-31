//! The game's colour grade, the last pass of its frame (da_hsvmatrix, read by
//! lib-agent in play and in the exe, 2026-10-17), for the vanilla path: the
//! picture through a colour matrix (HSLMatrix.vsh: the area's brightness times
//! its contrast times a saturation matrix, turned about the grey axis by its
//! hue, plus half of one less the contrast) and then each channel through the
//! area's own curve (HSLMatrix.psh; `cc_<area>.dds`, 256 by 1, a curve a
//! channel). Both come from the area's row of areadata.gda, found by its
//! AREA_ID; until areas are loaded the id is PARAGON_AREA_ID's.
//!
//! The enhanced path has Bevy's tonemapping and grading in its place.

use bevy::asset::embedded_asset;
use bevy::core_pipeline::fullscreen_material::{FullscreenMaterial, FullscreenMaterialPlugin};
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::render_resource::ShaderType;
use bevy::shader::ShaderRef;
use daolib_sys::{AreaGrade, Index, Picture};

pub struct GradePlugin;

impl Plugin for GradePlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "shaders/dao_grade.wesl");
        app.add_plugins(FullscreenMaterialPlugin::<GameGrade>::default());
    }
}

/// The pass's input, on the vanilla camera: the matrix's rows (offset in w) and the curve, 256
/// steps of red, green and blue.
#[derive(Component, ExtractComponent, Clone, Copy, ShaderType, Debug)]
#[extract_app(RenderApp)]
pub struct GameGrade {
    pub rows: [Vec4; 3],
    pub curve: [Vec4; 256],
}

impl Default for GameGrade {
    /// The identity: the picture as it is.
    fn default() -> Self {
        Self {
            rows: [
                Vec4::new(1.0, 0.0, 0.0, 0.0),
                Vec4::new(0.0, 1.0, 0.0, 0.0),
                Vec4::new(0.0, 0.0, 1.0, 0.0),
            ],
            curve: std::array::from_fn(|i| Vec3::splat(i as f32 / 255.0).extend(1.0)),
        }
    }
}

impl FullscreenMaterial for GameGrade {
    fn fragment_shader() -> ShaderRef {
        "embedded://paragon/render/shaders/dao_grade.wesl".into()
    }
}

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

/// The grade of the area whose AREA_ID is given, its curve read from its texture; the identity
/// curve where the row names none (lib-agent: the game's cc_default is the identity, give or take
/// one, the likely answer there).
pub fn of_area(install: &Index, area: i32) -> daolib_sys::Result<GameGrade> {
    let grade = install.area_grade(area)?;
    let mut out = GameGrade {
        rows: matrix(&grade),
        ..default()
    };
    if !grade.curve.is_empty() {
        let picture = Picture::decode(&install.read(&format!("{}.dds", grade.curve))?, false)?;
        if picture.width < 256 {
            return Err(daolib_sys::Error(format!(
                "{} is {} wide, not 256",
                grade.curve, picture.width
            )));
        }
        for (i, step) in out.curve.iter_mut().enumerate() {
            let px = &picture.rgba[i * 4..i * 4 + 4];
            *step = Vec4::new(f32::from(px[0]), f32::from(px[1]), f32::from(px[2]), 255.0) / 255.0;
        }
    }
    // Read before Bevy's logger starts, so to stderr.
    eprintln!(
        "area {area}'s grade: curve {:?}, brightness {}, contrast {}, hue {}, saturation {}",
        grade.curve, grade.brightness, grade.contrast, grade.hue, grade.saturation
    );
    Ok(out)
}

/// The area's grade, for the vanilla camera; none where no area is known.
#[derive(Resource, Clone, Copy, Default)]
pub struct AreaGradeSetting(pub Option<GameGrade>);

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
