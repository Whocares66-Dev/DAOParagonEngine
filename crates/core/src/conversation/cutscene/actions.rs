//! `EC::Cutscene::Actor`'s actions: the kinds, and each action's rules.

mod actor;
mod camera;
mod media;

pub use actor::{
    GoreTaker, action_change_visibility_reset, action_set_gore_update, jump_applies_at_bind, link_attached,
    link_offset, snap_to_walkmesh, undo_applied_gad, visibility_at_reset,
};
pub use camera::{
    LookPlace, PitchPlaces, apply_look_at_height, apply_look_at_pitch, look_at_seconds, make_active_camera,
};
pub use media::{
    FaceStop, MOVIE_EXTENSION, MovieStep, SpeakLineStop, action_animate_face_destructor, action_play_movie,
    action_play_movie_stop, action_sound_destructor, action_sound_stop, action_speak_line_destructor,
    action_speak_line_update, action_speak_line_voice, movie_step,
};

#[cfg(test)]
mod cutscene_tests;
#[cfg(test)]
mod euler_tests;
#[cfg(test)]
mod tests;

/// The kinds of action an actor's list holds (`Actor::CreateAction` 0x007DDAA0 switches on the field 5300 byte; any
/// other value makes no action). The number is the file's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ActionKind {
    PlayAnimation = 4,
    MakeActiveCamera = 11,
    CameraFov = 13,
    MoveSpline = 17,
    Rotate = 18,
    FrameBufferEffect = 19,
    Shake = 20,
    SpeakLine = 23,
    JumpToCamera = 24,
    JumpToPlace = 25,
    LinkToActor = 27,
    Headtracking = 28,
    Sound = 31,
    ChangeVisibility = 32,
    LightRadius = 33,
    LightIntensity = 34,
    LightColor = 35,
    TogglePhysics = 36,
    SnapToWalkmesh = 38,
    OrientationFollowsCurve = 39,
    DrawWeapon = 41,
    PlayMovie = 42,
    AutoAdjustHeight = 43,
    AnimateFace = 44,
    SetGore = 45,
    SetFog = 46,
    SkipMarker = 47,
}

impl ActionKind {
    /// Every kind, in the file's number order.
    pub const ALL: [Self; 27] = [
        Self::PlayAnimation,
        Self::MakeActiveCamera,
        Self::CameraFov,
        Self::MoveSpline,
        Self::Rotate,
        Self::FrameBufferEffect,
        Self::Shake,
        Self::SpeakLine,
        Self::JumpToCamera,
        Self::JumpToPlace,
        Self::LinkToActor,
        Self::Headtracking,
        Self::Sound,
        Self::ChangeVisibility,
        Self::LightRadius,
        Self::LightIntensity,
        Self::LightColor,
        Self::TogglePhysics,
        Self::SnapToWalkmesh,
        Self::OrientationFollowsCurve,
        Self::DrawWeapon,
        Self::PlayMovie,
        Self::AutoAdjustHeight,
        Self::AnimateFace,
        Self::SetGore,
        Self::SetFog,
        Self::SkipMarker,
    ];

    /// The kind a number names, none for one `CreateAction` makes no action of.
    pub fn from_number(n: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|k| *k as u8 == n)
    }
}

/// The stop a spoken line's and a face's constructor give it: the float 1e10 at 0x00B1FD44 (FLD at 0x007DC3DF and at
/// 0x007DD35F), past any cut's end.
pub const MADE_STOP: f32 = 1e10;

/// The stop an action of `kind_type` keeps once it is made. `Action::Action` (0x007DA530) reads the file's stop into
/// +0x8; a spoken line's constructor (`ActionSpeakLine::ActionSpeakLine` 0x007DC0D0, FSTP [ESI+0x8] at 0x007DC3EC) and
/// a face's (`ActionAnimateFace::ActionAnimateFace` 0x007DD1B0, CALL to the base at 0x007DD1E7, FSTP [ESI+0x8] at
/// 0x007DD367: both branches past the face's load, JE at 0x007DD348 and 0x007DD34E, land on the FLD) then overwrite it
/// with [`MADE_STOP`], whatever the file wrote, so the line or face is live to the cut's end and its file stop is never
/// one of the step's times. Every other kind keeps the file's stop.
///
/// The rest of the line's constructor is the host's when the voice is asked for: the line's NoVOIngame (5565,
/// 0x007DC2DD) skips what follows; the voice's event is `Conversation::BuildVoiceOverName` (0x007F2B70, CALL
/// 0x007DC329) of the line's string reference in the bank of field 5563, which only a line with a Text field builds and
/// only an event that resolves plays (`SoundEventInstance::Resolve` 0x005BA530, its instance freed where it does not,
/// 0x007DC385), on the actor's emitter (`SoundEmitter::AttachInstance` 0x005B9520).
///
/// Left to the host: the event that does not resolve (0x007DC383) is the host's voice lookup finding no clip, and the
/// emitter (0x007DC3B0) the speaker its request names, both over the bank's files. The line's face name (+0x28: field
/// 5562's string at 0x007DC214, overwritten at 0x007DC334 with `BuildVoiceOverName`'s line name, `<strref>` with the
/// event's own `_f` or `_m`) is the host's from the clip it found, whose name ends the same; its load by the face
/// manager (slot 0x20 at 0x007DC3CC) is a prefetch the host's lookup by name does when the face plays. The bank's
/// project (`CutscenePlayer::LoadSoundProject` 0x007D8140 at 0x007DC2FA) is not loaded: the host plays a cut's events
/// from the whole bank. The head move (field 5564, +0x68) and the begun bytes (+0x60..+0x62, cleared at 0x007DC27A) are
/// the reader's and the step's.
///
/// The rest of the face's constructor is the reader's and the host's: the face's name is its localised string's
/// reference (read at 0x007DD23B) with `_m` added, the head move (field 5564, +0x64, 0x007DD336) and the begun byte
/// (+0x60, cleared at 0x007DD2DF) are the reader's and the step's, and the face manager's `LoadAnimSet` (slot 0x20,
/// CALL at 0x007DD35D) is a prefetch the host's lookup by name does when the face plays.
pub fn made_stop(kind_type: u8, stop: f32) -> f32 {
    if kind_type == ActionKind::SpeakLine as u8 || kind_type == ActionKind::AnimateFace as u8 {
        MADE_STOP
    } else {
        stop
    }
}

/// Whether an action begins at one run, `local` seconds into it and `dt` since the actor's last run: only when
/// `local < 0.001` (the double at 0x00B23130) and `local - dt <= 0` (against the float zero at 0x00ADE210). One window,
/// tested by the same branches in three updates:
/// - `ActionSpeakLine::Update` (0x007CF840, 0x007CF877..0x007CF8B1) starts its line's voice; the player's +0x118 byte
///   it also tests is written by its constructors alone, as 0. A line first run later never sounds: the rest of the
///   update only goes on with what is already begun. Once begun it is not begun again (the action's +0x48, tested at
///   0x007CF8B7 and set at 0x007CF8C5).
/// - `ActionAnimateFace::Update` (0x007CE9A0: `local` at 0x007CE9B3, `local - dt` at 0x007CE9C8, +0x118 at 0x007CE9DA)
///   begins its face. A run outside it takes the seek path, which acts only in the player's state 5 (0x007CEA56), the
///   scrub the player never enters: so a face first run late never plays and is never moved.
/// - `ActionPlayMovie::Update` (0x007CE740) starts its movie ([`movie_step`]).
pub fn first_run_starts(local: f32, dt: f32) -> bool {
    local < FIRST_RUN_WINDOW && local - dt <= 0.0
}

/// The seconds into an action within which a run is its first (the double 0.001 at 0x00B23130), for a spoken line, a
/// face and a movie.
const FIRST_RUN_WINDOW: f32 = 0.001;
