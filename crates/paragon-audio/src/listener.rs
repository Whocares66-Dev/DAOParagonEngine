//! `CClientExoApp::UpdateSoundListener`: where a frame puts the listener.

use paragon_math::math::Vec3;
use paragon_types::GameMode;

// --- The listener
// -------------------------------------------------------------------------------------------------------

/// The height above the controlled creature's place the listener's blend starts from (`UpdateSoundListener`, the double
/// at 0x00B004D8 added at 0x005D66C1).
pub const LISTENER_PLAYER_HEIGHT: f32 = 1.8;

/// Where a frame puts FMOD's listener.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ListenerPlace {
    /// Left where it was (`UpdateSoundListener` in a conversation or a cutscene, 0x005D6657 and 0x005D6660, with no cut
    /// placing it).
    Keep,
    /// At this point, the game's space.
    At(Vec3),
}

/// `CClientExoApp::UpdateSoundListener` (0x005D6610), each frame, with a cut's own placing (`CutscenePlayer::Update`
/// 0x007E3D30 and `Step` 0x007DD4C0) where one plays. `camera` is the game camera's position (+0x70), `cut` the place a
/// playing cut gives: its camera actor's (`Step`'s `SetListenerPosition` at 0x007DD717), else the game camera's
/// (`Update`'s at 0x007E3DAC, taken where the cut has no camera actor, 0x007E3D8A). `blend` is the sound manager's
/// +0x38, the share of the way from the creature to the camera (`sound_settings` row 17), none where the table lacks
/// it, which draws nothing.
/// - In a load, the start menu or no mode (9, 8, -1: 0x005D663C, 0x005D6645, 0x005D664E) the listener goes to the
///   origin, with no creature.
/// - In a conversation or a cutscene (4, 5: 0x005D6660, 0x005D6657) the frame leaves it: only a playing cut moves it.
/// - Otherwise it goes to the camera (none where there is no camera, 0x005D6693), drawn toward the controlled
///   creature's place 1.8 m up (0x005D66B1..0x005D66C9) except in the fly camera (6, 0x005D6698) and the party picker
///   (12, 0x005D66A6): `SetListenerPosition` (0x005B6390) puts it at `player + (camera - player) * blend`.
pub fn update_sound_listener(
    mode: GameMode,
    camera: Option<Vec3>,
    controlled: Option<Vec3>,
    cut: Option<Vec3>,
    blend: Option<f32>,
) -> ListenerPlace {
    match mode {
        GameMode::Loading | GameMode::Pregame | GameMode::Invalid => ListenerPlace::At(Vec3::ZERO),
        GameMode::Dialog | GameMode::Cutscene => cut.map_or(ListenerPlace::Keep, ListenerPlace::At),
        _ => {
            let Some(camera) = camera else {
                return ListenerPlace::At(Vec3::ZERO);
            };
            let player = match mode {
                GameMode::FlyCam | GameMode::PartyPicker => None,
                _ => controlled.map(|Vec3 { x, y, z }| Vec3::new(x, y, z + LISTENER_PLAYER_HEIGHT)),
            };
            ListenerPlace::At(match (player, blend) {
                (Some(p), Some(b)) => p + (camera - p) * b,
                _ => camera,
            })
        }
    }
}
