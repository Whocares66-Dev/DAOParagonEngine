use crate::math::{Quat, Vec3};

/// The player's LOD position at a time (`CutscenePlayer::SampleLodPosition` 0x007D2CF0, written by 0x007D3A10 to the
/// layout's origin, +0x550): its three curves' values there turned by the origin's orientation (`RotateVector` of
/// +0x200), plus the origin (+0x1F0), turned by the stage's orientation (+0xB0), plus the stage's place (+0xA0); the
/// stage's place where the cut has not exactly three curves (the `CMP EAX, 0x3` at 0x007D2D16). `curves` is each LOD
/// curve's value at the time (`Curve::ValueAt` 0x007D2440), in the file's order: x, y, z.
pub fn sample_lod_position(stage: (Vec3, Quat), origin: (Vec3, Quat), curves: &[f32]) -> Vec3 {
    let &[x, y, z] = curves else {
        return stage.0;
    };
    stage.0 + stage.1.rotate(origin.0 + origin.1.rotate(Vec3::new(x, y, z)))
}

pub use paragon_audio::emitters::{EMITTER_LIFT_NO_RECORD, EMITTER_LIFT_OF_HEIGHT};

/// Where an actor's sound emitter is: `SoundEmitter::SoundEmitter` 0x005B8AA0 starts it at the origin, and
/// `Actor::SetModelPlace` (0x007CF450, at 0x007CF5D0) moves it to the actor's place, lifted for an actor that drives a
/// creature of the area by half the height of the creature's appearance record (0.9 where it has none). Every instance
/// attached to the emitter (`AttachInstance` 0x005B9520, `FlushTransformToInstances` 0x005B7710) is put there. `place`
/// is the actor's, none until it is placed.
pub fn emitter_position(place: Option<Vec3>, drives_creature: bool, height: Option<f32>) -> Vec3 {
    let Some(place) = place else {
        return Vec3::ZERO;
    };
    let lift = match (drives_creature, height) {
        (false, _) => 0.0,
        (true, None) => EMITTER_LIFT_NO_RECORD,
        (true, Some(height)) => height * EMITTER_LIFT_OF_HEIGHT,
    };
    place + Vec3::Z * lift
}

/// `CutscenePlayer::GetCameraView` (0x007CDC90): the cut's camera as the scene's camera takes it. Its place (+0x70) and
/// turn (+0x80) as the player holds them, and its field of view (+0x90) over the camera's aspect, width over height
/// (slot +0x1C of the scene's camera, 0x007CDCF1): the cut's figure is the horizontal measure and the answer the
/// vertical field.
pub fn get_camera_view(camera: (Vec3, Quat, f32), aspect: f32) -> (Vec3, Quat, f32) {
    let (position, orientation, fov) = camera;
    (position, orientation, fov / aspect)
}
