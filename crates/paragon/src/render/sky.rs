//! A level's sky dome (issue #25): its model, drawn by Sky.mat's ported shader
//! (`shaders/dao_sky.wesl`, material.rs's DaoSky) and kept about the eye as Sky.vsh puts it, at
//! the camera's place, very large.

use bevy::prelude::*;

/// The sky dome's root, under the level's root (the game's axes).
#[derive(Component)]
pub struct SkyDome;

pub struct SkyPlugin;

impl Plugin for SkyPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostUpdate, follow_eye.before(TransformSystems::Propagate));
    }
}

/// The dome at the camera's place, in its parent's (the game's) axes: Bevy's (x, y, z) is the
/// game's (x, -z, y).
fn follow_eye(
    cameras: Query<&Transform, (With<crate::render::render_path::PathCamera>, Without<SkyDome>)>,
    mut domes: Query<&mut Transform, With<SkyDome>>,
) {
    let Some(eye) = cameras.iter().next().map(|c| c.translation) else {
        return;
    };
    for mut dome in &mut domes {
        dome.translation = Vec3::new(eye.x, -eye.z, eye.y);
    }
}
