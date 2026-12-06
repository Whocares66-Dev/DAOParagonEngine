//! `EC::Cutscene::Actor`'s actions: the kinds, and each action's rules.

use crate::conversation::cutscene::actor::LOOK_AT_HEIGHT;
use crate::conversation::cutscene::actor_list::find_actor_by_id;
use crate::math::Quat;
use crate::math::Vec3;

/// The kinds of action an actor's list holds (`Actor::CreateAction` 0x007DDAA0 switches on the field 5300 byte; any other value
/// makes no action). The number is the file's.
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
    pub const ALL: [ActionKind; 27] = [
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

/// The stop a spoken line's constructor gives it: the float 1e10 at 0x00B1FD44 (FLD at 0x007DC3DF), past any cut's end.
pub const ACTION_SPEAK_LINE_STOP: f32 = 1e10;

/// `EC::Cutscene::Actor::ActionSpeakLine::ActionSpeakLine` (0x007DC0D0): the stop an action of `kind_type` keeps once it is
/// made. `Action::Action` (0x007DA530) reads the file's stop into +0x8; a spoken line's constructor then overwrites it with
/// [`ACTION_SPEAK_LINE_STOP`] (FSTP [ESI+0x8] at 0x007DC3EC), whatever the file wrote, so the line is live to the cut's end and
/// its file stop is never one of the step's times. Every other kind keeps the file's stop.
///
/// The rest of the constructor is the host's when the voice is asked for: the line's NoVOIngame (5565, 0x007DC2DD) skips
/// what follows; the voice's event is `Conversation::BuildVoiceOverName` (0x007F2B70, CALL 0x007DC329) of the line's
/// string reference in the bank of field 5563, which only a line with a Text field builds and only an event that resolves
/// plays (`SoundEventInstance::Resolve` 0x005BA530, its instance freed where it does not, 0x007DC385), on the actor's emitter
/// (`SoundEmitter::AttachInstance` 0x005B9520).
///
/// Left to the host: the event that does not resolve (0x007DC383) is the host's voice lookup finding no clip, and the
/// emitter (0x007DC3B0) the speaker its request names, both over the bank's files. The line's face name (+0x28: field
/// 5562's string at 0x007DC214, overwritten at 0x007DC334 with `BuildVoiceOverName`'s line name, `<strref>` with the
/// event's own `_f` or `_m`) is the host's from the clip it found, whose name ends the same; its load by the face manager
/// (slot 0x20 at 0x007DC3CC) is a prefetch the host's lookup by name does when the face plays. The bank's project
/// (`CutscenePlayer::LoadSoundProject` 0x007D8140 at 0x007DC2FA) is not loaded: the host plays a cut's events from the
/// whole bank. The head move (field 5564, +0x68) and the begun bytes (+0x60..+0x62, cleared at 0x007DC27A) are the
/// reader's and the step's.
pub fn action_speak_line(kind_type: u8, stop: f32) -> f32 {
    if kind_type == ActionKind::SpeakLine as u8 {
        ACTION_SPEAK_LINE_STOP
    } else {
        stop
    }
}

/// The stop a face's constructor gives it: the same float 1e10 at 0x00B1FD44 as a spoken line's (FLD at 0x007DD35F).
pub const ACTION_ANIMATE_FACE_STOP: f32 = ACTION_SPEAK_LINE_STOP;

/// `EC::Cutscene::Actor::ActionAnimateFace::ActionAnimateFace` (0x007DD1B0): the stop an action of `kind_type` keeps once it
/// is made. As for a spoken line ([`action_speak_line`]), `Action::Action` (0x007DA530, CALL at 0x007DD1E7) reads the file's
/// stop into +0x8 and the face's constructor then overwrites it with [`ACTION_ANIMATE_FACE_STOP`] (FSTP [ESI+0x8] at
/// 0x007DD367), whatever the file wrote: both branches past the face's load (JE at 0x007DD348 and 0x007DD34E) land on the
/// FLD, so every face is live to the cut's end and its file stop is never one of the step's times. Every other kind keeps
/// the stop it is given.
///
/// The rest of the constructor is the reader's and the host's: the face's name is its localised string's reference (read
/// at 0x007DD23B) with `_m` added, the head move (field 5564, +0x64, 0x007DD336) and the begun byte
/// (+0x60, cleared at 0x007DD2DF) are the reader's and the step's, and the face manager's `LoadAnimSet` (slot 0x20, CALL at
/// 0x007DD35D) is a prefetch the host's lookup by name does when the face plays.
pub fn action_animate_face(kind_type: u8, stop: f32) -> f32 {
    if kind_type == ActionKind::AnimateFace as u8 {
        ACTION_ANIMATE_FACE_STOP
    } else {
        stop
    }
}

/// Whether a spoken line asks for a voice at all (`ActionSpeakLine::ActionSpeakLine` 0x007DC0D0): not with its NoVOIngame
/// byte set (field 5565, the JNZ at 0x007DC2E3 past the event), not without a Text field (`text` none, JZ at 0x007DC312:
/// no event name built, so no instance at 0x007DC33D), and not without a bank, whose name `<bank>/VO/<strref>` no event
/// of the game resolves (`Resolve` false at 0x007DC383). The event the host then looks for is
/// [`crate::conversation::voice::build_voice_over_name`]'s.
pub fn action_speak_line_voice(text: u32, bank: &str, no_vo_in_game: bool) -> bool {
    !no_vo_in_game && text != u32::MAX && !bank.is_empty()
}

/// Whether `ActionSpeakLine::Update` (0x007CF840) starts its line's voice at one run, `local` seconds into the action and `dt`
/// since the actor's last run: only when `local < 0.001` (the double at 0x00B23130) and `local - dt <= 0` (against the float zero
/// at 0x00ADE210); the player's +0x118 byte, tested at 0x007CF877..0x007CF8B1, is written by its constructors alone, as 0. A
/// line first run later never sounds: the rest of the update only goes on with what is already begun. Once begun it is not
/// begun again (the action's +0x48, tested at 0x007CF8B7 and set at 0x007CF8C5).
pub fn speak_line_starts(local: f32, dt: f32) -> bool {
    local < FIRST_RUN_WINDOW && local - dt <= 0.0
}

/// The seconds into an action within which a run is its first (the double 0.001 at 0x00B23130), for a spoken line, a face
/// and a movie.
const FIRST_RUN_WINDOW: f32 = 0.001;

/// `EC::Cutscene::Actor::ActionSpeakLine::Update` (0x007CF840): the subtitle a line's first run ([`speak_line_starts`]) hands
/// the cutscene's GUI (`GameModeCutscene::SetSubtitle` 0x00691FF0, CALL at 0x007CFA94), the line's string reference; a line
/// with none hands the empty text, which shows nothing in place of the line before. Only that run sets it: a line run later,
/// or one whose start a seek passed over, leaves the subtitle as it was. Set anew, the text is shown even where the same
/// line's was cleared before (`ClearSubtitle` 0x006920B0 only empties the GUI's text): the host forgets that clearing.
///
/// Left to the host or out: a line cut's first run hands the same text to the conversation's GUI instead
/// (`GameModeDialog::SetNPCLine` 0x0068CED0, CALL 0x007CFAB7, mode 4), which the conversation's own view of its line
/// already shows (`ConversationView::line`); the log at 0x007CFABC is behind `Stub::ReturnFalse`; the face's seek at
/// 0x007CFB59 needs the player's state 5 while seeking, where the step leaves a spoken line out ([`skips_when_seeking`](crate::conversation::cutscene::actor::skips_when_seeking));
/// with no movie capture (`IsCapturingMovie` 0x0068CD60, CALL 0x007CF96F) the face is always handed the line's event.
pub fn action_speak_line_update(text: u32) -> Option<u32> {
    (text != u32::MAX).then_some(text)
}

/// Whether `ActionAnimateFace::Update` (0x007CE9A0) begins its face at one run: the same first-run window as
/// [`speak_line_starts`], tested by the same three branches (`local` against the double at 0x00B23130 at 0x007CE9B3, `local - dt`
/// against zero at 0x007CE9C8, the player's +0x118 at 0x007CE9DA, never set). A run outside it takes the seek path, which acts
/// only in the player's state 5 (0x007CEA56), the scrub the player never enters: so a face first run late never plays and is
/// never moved.
pub fn animate_face_starts(local: f32, dt: f32) -> bool {
    speak_line_starts(local, dt)
}

/// `ActionJumpToPlace::OnBind` (0x007CD3C0): once per action after its actor is bound, the jump is made at once (`Update(0, 0)`) when
/// the action starts at or before 0, so the actor stands there before the first step.
pub fn jump_applies_at_bind(start: f32) -> bool {
    start <= 0.0
}

/// An animation action's travel flags and the travel it last applied directly. The constructor (0x007DAD20) reads three bytes of
/// the file: PlayGad into the action's +0x80, BlendGad into +0x81, ExtendGad into +0x82. `ApplyGadStep` (0x007D92E0) keeps a direct
/// step's delta (+0x90) and orientation (+0xA0); each update starts by resetting them (`ResetAppliedGad` 0x007CD360: zero and the
/// identity).
#[derive(Clone, Copy, Debug)]
pub struct AppliedGad {
    pub play_gad: bool,
    pub blend_gad: bool,
    pub extend_gad: bool,
    pub position: Vec3,
    pub orientation: Quat,
}

/// `ActionPlayAnimation::UndoAppliedGad` (0x007D10B0): a clip with PlayGad and neither BlendGad nor ExtendGad (0x007D10C3,
/// 0x007D10CC, 0x007D10D5) gives back its last direct step: the actor's place less the delta, its orientation times the
/// conjugate of the one it multiplied in (`cur x conj(applied)`); then the record is reset (`ResetAppliedGad` CALL 0x007D113E).
/// None where there is nothing to undo.
pub fn undo_applied_gad(g: &AppliedGad, local_position: Vec3, local_orientation: Quat) -> Option<(Vec3, Quat)> {
    if !g.play_gad || g.blend_gad || g.extend_gad {
        return None;
    }
    Some((
        local_position - g.position,
        local_orientation * g.orientation.conjugate(),
    ))
}

/// `ActionMakeActiveCamera::Update` (0x007D11E0): an id of -1 leaves the player's active camera as it is; any other id sets it to
/// the actor of that id (`FindActorById`), which clears it if there is none. `ids` are the actors' ids; the result is an index.
pub fn make_active_camera(current: Option<usize>, ids: &[i32], id: i32) -> Option<usize> {
    if id == -1 { current } else { find_actor_by_id(ids, id) }
}

/// `ActionSnapToWalkmesh::Update` (0x007DCD50): where the actor's world position, snapped to the walkmesh, differs from where it
/// is, both its base place (+0x90) and its current stage-local place move by that difference. `snapped` is the snapped world
/// position or none where the snap failed; answers the new (base, local) places.
pub fn snap_to_walkmesh(world: Vec3, snapped: Option<Vec3>, base: Vec3, local: Vec3) -> Option<(Vec3, Vec3)> {
    let s = snapped?;
    let d = s - world;
    Some((base + d, local + d))
}

/// `ActionLinkToActor::Update` (0x007D3CF0), the offset of a link that uses one (UseOffset, +0x30): the linked actor's stage-local
/// place less its origin's (`CutsceneActorOriginPos`, actor +0xE0), turned by the inverse of its origin's orientation (+0xF0), and
/// its stage-local orientation turned the same way (`conj(origin) x local`). It is the offset `Object::AttachToObjectNode`
/// (0x0054D860) is given, which `ObjectAttachDependency::Update` (0x00568DB0) puts at the node's place plus the node's turn of
/// the translation, the node's orientation times the rotation. Without UseOffset the link has no offset: the model sits on its node.
pub fn link_offset(
    local_position: Vec3,
    local_orientation: Quat,
    origin_position: Vec3,
    origin_orientation: Quat,
) -> (Vec3, Quat) {
    let inverse = origin_orientation.conjugate();
    (
        inverse.rotate(local_position - origin_position),
        inverse * local_orientation,
    )
}

/// Whether a link is attached at a local time (`ActionLinkToActor::Update` 0x007D3CF0, `ActionLinkToActor::Unlink` 0x007D1150):
/// every live update attaches the model, and the update with `stop - start <= tLocal` detaches it again (0x007D4015), so it is
/// seen only on the frames before its length. Reset and the destructor detach too.
pub fn link_attached(start: f32, stop: f32, t_local: f32) -> bool {
    t_local < stop - start
}

/// The extension a movie action's name takes when it has none (the wide string at 0x00B235F8, PUSH at 0x007DCFBC).
pub const MOVIE_EXTENSION: &str = ".bik";

/// `EC::Cutscene::Actor::ActionPlayMovie::ActionPlayMovie` (0x007DCF20): the name a movie action's player is asked for, from
/// the file's field 5740 (0x166C, read at 0x007DCF8C..0x007DCFA8): as written where it holds a "." anywhere (`find('.')` at
/// 0x007DCFB3, `JGE` at 0x007DCFBA), else with [`MOVIE_EXTENSION`] appended (0x007DCFC8..0x007DCFD5). The started byte
/// (+0x44) begins clear (0x007DD031).
///
/// Left to the host: a name with no ":" is looked up among the folder sources (`ResolveFilePath` 0x004C5950, CALL at
/// 0x007DCFFF), the host's install lookup; outside the seeking state (player +0x94 not 5, 0x007DD00D) the graphics' movie
/// player (slot +0xC0) is handed the name ahead of the start (its slot 0, CALL at 0x007DD02D), which the host does as the
/// movie starts.
pub fn action_play_movie(movie: &str) -> String {
    if movie.contains('.') {
        movie.to_owned()
    } else {
        format!("{movie}{MOVIE_EXTENSION}")
    }
}

/// What `ActionPlayMovie::Update` (0x007CE740) does in a step (its state 5 branch, which does nothing, is never entered): the
/// first step at or before `dt` into the action ([`speak_line_starts`]' window) starts the movie and the OnMovie ducking sound; once
/// started, a step at or past the action's length (`stop - start <= tLocal`) stops it and goes no further; every other step
/// moves the movie on to `tLocal`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovieStep {
    Nothing,
    Start,
    StartAndAdvance,
    Stop,
    Advance,
}

pub fn movie_step(started: bool, t_local: f32, dt: f32, length: f32) -> MovieStep {
    if !started {
        return if speak_line_starts(t_local, dt) {
            MovieStep::StartAndAdvance
        } else {
            MovieStep::Advance
        };
    }
    if length <= t_local {
        MovieStep::Stop
    } else {
        MovieStep::Advance
    }
}

/// `EC::Cutscene::Actor::ActionPlayMovie::Stop` (0x007CE880), a movie action's slot +0xC: the graphics' movie player is
/// stopped (its slot +0x18, CALL at 0x007CE8CF: the host's player, which every call of this asks), the movie's ducking
/// event is stopped (`ForScript_StopSound("audio_categories/ducking/OnMovie")`, CALL 0x005BA100 at 0x007CE8F3) and the
/// action's started byte (+0x44) cleared (0x007CE909: `action`, its actor and action, out of the cut's `started`), so a
/// later run in its start window starts the movie again. It never reads the started byte: it acts on a movie action
/// that never started as on one that plays. Three callers reach it:
/// - `ActionPlayMovie::Update` (0x007CE740) at the movie's length (0x007CE867), for that action ([`player::starts`](crate::conversation::cutscene::player::starts), which
///   has cleared the byte within its own run already);
/// - `Actor::ResetActions` (0x007D0B20, slot +0xC of every action) as the clock seeks to a skip marker
///   (`CutscenePlayer::Update` 0x007E3D30 in state 3, CALLs at 0x007E4354 and 0x007E4365, before the seek's `Step`), for
///   every movie action of the cut;
/// - `ActionPlayMovie::Reset` (0x007CE920, slot +0x8) from `Actor::Reset` (0x007D8920) at the cut's teardown
///   (`CutscenePlayer::Teardown` 0x007E10A0, the state set to 7 at 0x007E10E3 first), for every movie action.
///
/// Its test of the player's state against 5 (the JZ at 0x007CE8B6, which skips all of it) is not ported: the player
/// enters state 5 only with bit 4 of its +0x99 (0x007E3FA3), which none of its writers sets, and each caller above runs in
/// state 3 or 7.
pub fn action_play_movie_stop(
    sounds: &mut Vec<crate::gui::sound::SoundRequest>,
    started: &mut std::collections::HashSet<(usize, usize)>,
    action: (usize, usize),
) {
    sounds.push(crate::gui::sound::SoundRequest::Stop {
        event: crate::audio::ducking::ON_MOVIE.into(),
    }); // CALL 0x005BA100 at 0x007CE8F3
    started.remove(&action); // MOV byte ptr [ESI + 0x44], 0x0 at 0x007CE909
}

/// `EC::Cutscene::Actor::ActionSound::Stop` (0x007CD2D0), a sound action's slot +0xC, as a seek's `Actor::ResetActions`
/// (0x007D0B20) runs it on every action before the seek's step: its instance is stopped (`SoundEventInstance::Stop`, CALL
/// 0x005B9330: the host's) and its started byte (+0x48) cleared (0x007CD2E1: `action`, its actor and action, out of the cut's
/// `started`), so the sound's next live run ([`player::starts`](crate::conversation::cutscene::player::starts), `ActionSound::Update` 0x007D3100) starts it again from its
/// beginning: a run of a frame's step after the seek, the seek's own step running none of it. An action with no instance (no event path: the constructor 0x007DA670 makes none) is left as it is, and its
/// update leaves at its own test of the instance (`TEST ECX, ECX` at 0x007D3233, `JZ` at 0x007D3235) before the byte's
/// compare at 0x007D324A.
pub fn action_sound_stop(started: &mut std::collections::HashSet<(usize, usize)>, action: (usize, usize)) {
    started.remove(&action); // MOV byte ptr [ESI + 0x48], 0x0 at 0x007CD2E1
}

/// How `~ActionAnimateFace` stops its actor's face player ([`action_animate_face_destructor`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FaceStop {
    /// `StopAnimation`'s first argument (+0x7D of the player), pushed 0 at 0x007D992E.
    pub rest: bool,
    /// Its second: the voice attached to a face still playing is stopped (0x0084EE21).
    pub stop_voice: bool,
    /// `CancelFadeOut` (slot 0x20, CALL at 0x007D994D) run after the stop.
    pub cancel_fade: bool,
}

/// `EC::Cutscene::Actor::ActionAnimateFace::~ActionAnimateFace` (0x007D98D0), for every face action of a cut let go: its
/// actor's face player (`GetFacialAnimationPlayer` 0x007CE3A0), whatever face it plays, a voice's or the cut's, is stopped
/// (`StopAnimation`, slot 0x1C, CALL at 0x007D9932) with its first argument 0 and its second set where the player's skipped
/// byte (+0x119, [`skip`](crate::conversation::cutscene::cutscene_player::CutscenePlayer::skip)) is clear (`SETZ` at 0x007D992A), so a voice attached to a playing face is stopped unless the cut
/// was skipped past its run time; then where the player's +0x1B4 byte (`stop_on_release`, [`player::shows_continue`](crate::conversation::cutscene::player::shows_continue)) is
/// set (0x007D9944) its fade is cancelled. A second face action of the same actor finds the face stopped already and only
/// sets the rest flag and cancels again, which changes nothing.
///
/// Left: an actor with no face player (the JZ at 0x007D9913), which the app's face glue does nothing for; the face
/// resource handed back to the manager (slot 0x24, CALL at 0x007D995F), the app's face sets being cached for the run; and
/// the action's own storage (its begun byte at 0x007D9964, its three strings, `Action::~Action` at 0x007D9995), which is
/// dropped with the cut.
pub fn action_animate_face_destructor(skipped: bool, stop_on_release: bool) -> FaceStop {
    FaceStop {
        rest: false,
        stop_voice: !skipped,
        cancel_fade: stop_on_release,
    }
}

/// How `~ActionSpeakLine` lets go of its line ([`action_speak_line_destructor`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpeakLineStop {
    /// The actor's face player, stopped as a face action's destructor stops it.
    pub face: FaceStop,
    /// The line's own voice stopped (`SoundEventInstance::FreeEvent` and the instance deleted); else pinned
    /// (`PinProject(true)`) to play out with no owner.
    pub stop_voice: bool,
}

/// `EC::Cutscene::Actor::ActionSpeakLine::~ActionSpeakLine` (0x007D9760, daodecomp Cutscene.cpp:5134-5172), for every
/// spoken line of a cut let go: its actor's face player stopped as [`action_animate_face_destructor`] stops it
/// (`StopAnimation(false, !playedThrough)`, then `CancelFadeOut` where the player's +0x1B4 byte is set); then the line's
/// voice event, where it holds one, freed where +0x1B4 is set (a cut skipped to its end:
/// `HandleMessage_SkipCutsceneMessage` 0x00691D60 sets it at 0x00691E32), else pinned to play out. So a cut skipped
/// partway silences the line it was speaking, and a cut that reached its end lets its line finish.
///
/// Left: the face set handed back to the manager (`UnloadAnimSet`), the app's face sets being cached for the run; and
/// the cutscene mode's subtitle cleared where the player is still in state 3 (`ClearCutsceneSubtitle`), which a release
/// never meets: the teardown sets state 7 first (0x007E10E3).
pub fn action_speak_line_destructor(played_through: bool, stop_on_release: bool) -> SpeakLineStop {
    SpeakLineStop {
        face: action_animate_face_destructor(played_through, stop_on_release),
        stop_voice: stop_on_release,
    }
}

/// `EC::Cutscene::Actor::ActionSound::~ActionSound` (0x007D91A0), for every sound action of a cut let go: `kept` (the
/// cut's sounds) is emptied and the instances to stop are answered. Each action holding an instance (+0x28, the JZ at
/// 0x007D91DE) takes it off its actor's list (`VectorRemoveValue` at 0x007D91F4) and lets go of it (0x007D922E) on both
/// branches, so the cut holds none after and a later cut's seek, release or emitter never reaches a sound of this one.
/// Where the player's +0x1B4 byte is set (`stop`, the "(Continue.)" flag, [`player::shows_continue`](crate::conversation::cutscene::player::shows_continue); the JNZ at
/// 0x007D9209) the instance is destroyed (`~SoundEventInstance` 0x005BA350, which stops it with the event's fade): every
/// sound is answered. Where it is clear the instance is pinned (`PinProject(true)` 0x005BAF30: its +0xBE byte, by which
/// `SoundManager::Update` 0x005BD880 destroys it once it has stopped) and plays out with no owner: none is answered but
/// the host's loops.
///
/// `loops` is the host's, not the exe's: a pinned instance still playing is stopped by the manager only 3 s past the
/// maximum of its +0x20 parameter (0x005BD880), a parameter moving as the event plays, which the host's mixer has none
/// of; so a looping sound, which would not end, is stopped with its cut.
///
/// Left: the second null test of +0x28 (0x007D921A), the field tested at 0x007D91D4 and not written between; the
/// project `PinProject` loads (`SoundManager::LoadProject` at 0x005BAFF3), the host playing a cut's events from the whole
/// bank ([`crate::audio::sound_set`]'s `load_project`); the path's string (0x007D923D) and the base's destructor (0x007D9040),
/// which ownership does.
pub fn action_sound_destructor<T>(kept: &mut Vec<T>, stop: bool, loops: impl Fn(&T) -> bool) -> Vec<T> {
    let mut stopped = std::mem::take(kept); // CALL 0x007D91F4, MOV dword ptr [ESI + 0x28], 0x0 at 0x007D922E
    if !stop {
        stopped.retain(loops); // JNZ 0x007D9209 not taken: pinned (CALL 0x007D9210), left playing
    }
    stopped
}

/// `EC::Cutscene::Actor::ActionChangeVisibility::Reset` (0x007D44D0), run by the action's destructor (0x007DBAE0): the
/// visibility its actor is set back to (`Actor::SetVisible` 0x007D4220). With a creature mapped (`GetMappedCreature`
/// 0x007CDD10: the actor's object id through `GetCreatureById` 0x005D58C0, which answers none for an object that is no
/// creature) it is the creature's `IsActive` (slot 0x6C of the holder at +0x70, CALL at 0x007D44E7, `CCObject::IsActive`
/// 0x00699FA0: active with no deactivation pending); with none it is visible (`PUSH 0x1` at 0x007D44F7).
///
/// `GetMappedCreature`'s own tests, an id of -1 (0x007CDD16) and no client app (0x007CDD21), are `object` being none: an
/// actor bound to nothing has no id, and the app exists while a cut plays.
pub fn action_change_visibility_reset(world: &crate::world::World, object: Option<u32>) -> bool {
    object
        .filter(|&object| {
            world
                .get(object)
                .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature)
        })
        .is_none_or(|object| world.activity(object).is_some_and(|a| a.is_active()))
}

/// What a SetGore action's level is put on ([`action_set_gore_update`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoreTaker {
    /// The mapped creature's appearance, through `CAppearance::SetGore` (0x00747C40, [`crate::world::World::set_gore`]:
    /// within 0 and 1), which its model then draws as `CCCreature::ApplyGoreLevel` (0x006B73C0) reads it back: 0 with
    /// the `ShowGore` option off ([`crate::world::creature::gore::threshold`]).
    Appearance(u32),
    /// The actor's own model, through `SetModelGoreThreshold` (0x006B1BC0): the level as given, unclamped, and whatever
    /// the `ShowGore` option says, for no appearance's getter is asked.
    Model,
}

/// `EC::Cutscene::Actor::ActionSetGore::Update` (0x007CFCA0), every live update: what takes the action's level (its +0x28).
/// With a creature mapped (`GetMappedCreature` 0x007CDD10: the actor's object id through `GetCreatureById` 0x005D58C0,
/// none for an object that is no creature) it is that creature's appearance (the CALLs at 0x007CFCC3 and 0x007CFCD1).
/// With none (the JZ at 0x007CFCB0) it is the model `Actor::GetEntity` (0x007CF410, at 0x007CFCDE) gives, where it gives
/// one (the JZ at 0x007CFCE5). For an actor with an object id that is the same lookup again, so none; for one with no id
/// it is the figure at the actor's +0x1E0, which `Actor::Bind` (0x007E36B0) assembles from the creature template only for
/// an actor that names no model (the name's length at +0x3C zero, 0x007E3889, and the template's at +0x1D8 not,
/// 0x007E3902): an actor that names a model has the bare model at +0x154 instead (0x007E38B5, 0x007E38F7), which
/// `GetEntity` does not answer, and takes no gore. The host puts the level on the figure it drew for the actor, if it
/// drew one (the template's model not made leaves +0x1E0 null, 0x007E3947).
///
/// Left: the creature with no appearance (+0x7B0 null, the JZ at 0x007CFCBA), whose model would take the level
/// straight: every creature of the world has its appearance's gore ([`crate::world::World::set_gore`]).
pub fn action_set_gore_update(
    world: &crate::world::World,
    object: Option<u32>,
    model: &str,
    creature: &str,
) -> Option<GoreTaker> {
    match object {
        Some(object) => world
            .get(object)
            .filter(|o| o.kind == crate::world::state::object::ObjectType::Creature)
            .map(|_| GoreTaker::Appearance(object)),
        None => (model.is_empty() && !creature.is_empty()).then_some(GoreTaker::Model),
    }
}

/// One place a stage camera looks at, for [`apply_look_at_height`]: its ground delta (`GetGroundDelta` 0x007DC890) and the height of the actor
/// that jumped to it (`FindActorJumpedToPlaceAt` 0x007D0360 then `GetHeight`), none when no actor did.
#[derive(Clone, Copy, Debug)]
pub struct LookPlace {
    pub ground_delta: f32,
    pub actor_height: Option<f32>,
}

/// The places a stage camera's LookingAtSecondary names (`Stage::GetCameraPose` 0x007D1EA0, the `Split` at 0x007D2117): the
/// text cut at each space, the one delimiter (the literal at 0x00AF0CA4 is a space and its terminator), an empty part
/// between two spaces or at either end left out (`ECString::Split` 0x004C4C20 keeps a part only where it has a
/// character). A backslash or a colon is part of a tag.
pub fn look_at_seconds(names: &str) -> impl Iterator<Item = &str> {
    names.split(' ').filter(|tag| !tag.is_empty())
}

/// `ActionJumpToCamera::ApplyLookAtHeight` (0x007DE060): the camera's z added for a LookingAtType of 1 or 3. Each place an actor
/// jumped to counts: its ground delta, and for type 1 the actor's height less 1.75; the sum is divided by the count (a sum of none
/// is 0). `places` are the primary then each secondary, in order.
pub fn apply_look_at_height(looking_at_type: u8, places: &[LookPlace]) -> f32 {
    let (mut sum, mut count) = (0.0f32, 0u32);
    for place in places {
        if let Some(height) = place.actor_height {
            sum += place.ground_delta;
            if looking_at_type == 1 {
                sum += height - LOOK_AT_HEIGHT;
            }
            count += 1;
        }
    }
    if count == 0 { sum } else { sum / count as f32 }
}

/// What `ApplyLookAtPitch` (0x007DE220) reads: the heights and ground deltas of the actors that jumped to the camera's
/// LookingFrom place (A) and its LookingAt place (B), and the two places' world positions.
#[derive(Clone, Copy, Debug)]
pub struct PitchPlaces {
    pub height_a: f32,
    pub ground_delta_a: f32,
    pub ground_delta_b: f32,
    pub height_b: f32,
    pub place_a: Vec3,
    pub place_b: Vec3,
}

/// `ApplyLookAtPitch` (0x007DE220) for a camera at `position` turned `orientation` (the stage-placed pose, a LookingAtType of 2): the
/// new (position, orientation). With d the camera's z less A's, the z becomes `z + d * (heightA / 1.75) - d + groundDeltaA`
/// (0x007DE35C..0x007DE387, the z's sum at 0x007DE3B5). The pitch is `atan(vertical / horizontal)`: the vertical part `heightB - 1.75 + groundDeltaB` less
/// that lift (0x007DE3AF..0x007DE3C1), the horizontal the x and y length of B less the camera's old position projected on the
/// camera's forward (`Vector3::ProjectOnto`, the z taken as 0, 0x007DE3D1); the camera's turn is multiplied on the left
/// by that angle about its own X axis (`FromAxisAngle` 0x004CBC40 of `GetXAxis` 0x004CBCE0, `Multiply` 0x007DE434).
/// As on the x87: `heightB - 1.75 + groundDeltaB` is rounded to a float only once it is whole (0x007DE3B9), and the lift is taken
/// from it into a double (0x007DE3C5); the horizontal's squared sum is rounded to a float before `_CIsqrt` (0x007DE3D7), and the
/// double vertical over it rounded to a float before `_CIatan` (0x007DE3F0), which works it wide and whose answer is rounded
/// to a float (0x007DE3FD). The places come in as world positions: the caller puts each stage place by the stage's pose
/// with [`set_stage_place`](crate::conversation::cutscene::actor::set_stage_place), this function's `RotateVector` and `ADDPS` (0x007DE2E3..0x007DE329). Its fourth lane (+0xAC,
/// 0x007DE2E8) is summed and never read, and the z's `FLDZ` square (0x007DE3D1) adds nothing: neither is written here.
pub fn apply_look_at_pitch(position: Vec3, orientation: Quat, p: &PitchPlaces) -> (Vec3, Quat) {
    let wide = f64::from;
    let Vec3 { x: px, y: py, z: pz } = position;
    let Vec3 {
        x: _,
        y: _,
        z: place_a_z,
    } = p.place_a;
    let d = pz - place_a_z;
    let lift = d * (p.height_a / LOOK_AT_HEIGHT) - d + p.ground_delta_a;
    let Vec3 { x: bx, y: by, z: bz } = p.place_b;
    let v = Vec3::new(bx - px, by - py, bz - pz);
    let forward = orientation.y_axis();
    let Vec3 { x: hx, y: hy, z: _ } = v.project_onto(forward);
    let horizontal = ((wide(hx) * wide(hx) + wide(hy) * wide(hy)) as f32).sqrt();
    let rise = (wide(p.height_b) - wide(LOOK_AT_HEIGHT) + wide(p.ground_delta_b)) as f32;
    let vertical = wide(rise) - wide(lift);
    let angle = wide((vertical / wide(horizontal)) as f32).atan() as f32;
    let right = orientation.x_axis();
    let turned = Quat::from_axis_angle(right, angle) * orientation;
    (Vec3::new(px, py, pz + lift), turned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::cutscene::actor::live;
    use crate::conversation::cutscene::actor_list::keep_created_actions;
    use crate::conversation::cutscene::actor_list::step_times;
    use crate::conversation::cutscene::player;
    use crate::conversation::cutscene::step;
    use crate::conversation::cutscene::tests_support::near_turn;

    /// Fixture: a spoken line of the cut's first actor, as made, its file stop `file_stop`.
    fn line_actor(start: f32, file_stop: f32) -> step::Actor {
        step::Actor {
            id: 1,
            origin_position: Vec3::ZERO,
            origin_orientation: Quat::IDENTITY,
            pose: None,
            previous_pose: None,
            camera_target: None,
            actions: vec![step::Action {
                kind_type: ActionKind::SpeakLine as u8,
                start,
                stop: action_speak_line(ActionKind::SpeakLine as u8, file_stop),
                text: 7,
                ..Default::default()
            }],
        }
    }

    /// FSTP [ESI+0x8] at 0x007DC3EC: a spoken line's stop is the constructor's 1e10, whatever the file wrote; `Action::Action`
    /// (0x007DA530) leaves the file's stop on every other kind.
    #[test]
    fn action_speak_line_0x007dc0d0_a_line_keeps_1e10_whatever_the_file_wrote() {
        for file_stop in [0.0, 2.0, 30.0] {
            assert_eq!(
                action_speak_line(ActionKind::SpeakLine as u8, file_stop),
                ACTION_SPEAK_LINE_STOP
            );
        }
        for kind in [ActionKind::PlayAnimation, ActionKind::Sound, ActionKind::PlayMovie] {
            assert_eq!(action_speak_line(kind as u8, 2.0), 2.0);
        }
    }

    /// The jump past the voice (JNZ 0x007DC3DF at 0x007DC2E3) lands on the FLD of the stop: a line with NoVOIngame asks for no
    /// voice yet still keeps the 1e10 stop, which takes no part of the voice.
    #[test]
    fn action_speak_line_0x007dc0d0_a_line_with_no_voice_in_game_still_keeps_1e10() {
        assert!(!action_speak_line_voice(7, "vo_bank", true));
        assert_eq!(
            action_speak_line(ActionKind::SpeakLine as u8, 2.0),
            ACTION_SPEAK_LINE_STOP
        );
    }

    /// 0x007DC2E3: NoVOIngame (field 5565) set skips the event; clear, a line with a Text and a bank asks for its voice.
    #[test]
    fn action_speak_line_0x007dc0d0_no_voice_in_game_asks_for_no_voice() {
        assert!(!action_speak_line_voice(7, "vo_bank", true));
        assert!(action_speak_line_voice(7, "vo_bank", false));
    }

    /// JZ at 0x007DC312: a line with no Text field builds no event name, so no instance is made (0x007DC33D).
    #[test]
    fn action_speak_line_0x007dc0d0_a_line_with_no_text_asks_for_no_voice() {
        assert!(!action_speak_line_voice(u32::MAX, "vo_bank", false));
        assert!(!action_speak_line_voice(u32::MAX, "vo_bank", true));
    }

    /// The made stop with `ActionSpeakLine::Update`'s gate ([`player::starts`]): a line whose file stop lies before its start
    /// would never be live, yet with the constructor's stop it begins at its first run in the window, and is still live well
    /// past where the file had it stop.
    #[test]
    fn action_speak_line_0x007dc0d0_a_line_begins_whatever_its_file_stop() {
        let actors = [line_actor(1.0, 0.5)];
        let mut started = std::collections::HashSet::new();
        assert_eq!(
            player::starts(&actors, &[1.0], 0.9, 1.0, false, true, &mut started),
            [player::Started::Line(0, 0)]
        );
        assert!(live(actors[0].actions[0].start, actors[0].actions[0].stop, 100.0));
    }

    /// `CutscenePlayer::CollectStepTimes` (0x007DA0F0) reads each action's +0x8: a line's file stop, overwritten by the
    /// constructor, is never one of the step's times, while another kind's stop is.
    #[test]
    fn action_speak_line_0x007dc0d0_a_lines_file_stop_is_no_step_time() {
        let made = |kind: ActionKind| (1.0, action_speak_line(kind as u8, 2.0));
        let line = step_times([made(ActionKind::SpeakLine)], [], 1.5, 3.0);
        assert_eq!(line, [3.0]);
        let movie = step_times([made(ActionKind::PlayMovie)], [], 1.5, 3.0);
        assert_eq!(movie, [2.0, 3.0]);
    }

    /// Fixture: a face of the cut's first actor, as made, its file stop `file_stop`.
    fn face_actor(start: f32, file_stop: f32) -> step::Actor {
        step::Actor {
            id: 1,
            origin_position: Vec3::ZERO,
            origin_orientation: Quat::IDENTITY,
            pose: None,
            previous_pose: None,
            camera_target: None,
            actions: vec![step::Action {
                kind_type: ActionKind::AnimateFace as u8,
                start,
                stop: action_animate_face(ActionKind::AnimateFace as u8, file_stop),
                text: 7,
                ..Default::default()
            }],
        }
    }

    /// FSTP [ESI+0x8] at 0x007DD367: a face's stop is the constructor's 1e10, whatever the file wrote; every other kind,
    /// a spoken line's included, keeps the stop it is given.
    #[test]
    fn action_animate_face_0x007dd1b0_a_face_keeps_1e10_whatever_the_file_wrote() {
        for file_stop in [0.0, 2.0, 30.0] {
            assert_eq!(
                action_animate_face(ActionKind::AnimateFace as u8, file_stop),
                ACTION_ANIMATE_FACE_STOP
            );
        }
        for kind in [ActionKind::PlayAnimation, ActionKind::SpeakLine, ActionKind::PlayMovie] {
            assert_eq!(action_animate_face(kind as u8, 2.0), 2.0);
        }
    }

    /// The made stop with `ActionAnimateFace::Update`'s gate ([`player::starts`]): a face whose file stop lies before its
    /// start would never be live, yet with the constructor's stop it begins at its first run in the window, and is still
    /// live well past where the file had it stop.
    #[test]
    fn action_animate_face_0x007dd1b0_a_face_begins_whatever_its_file_stop() {
        let actors = [face_actor(1.0, 0.5)];
        let mut started = std::collections::HashSet::new();
        assert_eq!(
            player::starts(&actors, &[1.0], 0.9, 1.0, false, true, &mut started),
            [player::Started::Face(0, 0)]
        );
        assert!(live(actors[0].actions[0].start, actors[0].actions[0].stop, 100.0));
    }

    /// `CutscenePlayer::CollectStepTimes` (0x007DA0F0) reads each action's +0x8: a face's file stop, overwritten by the
    /// constructor, is never one of the step's times.
    #[test]
    fn action_animate_face_0x007dd1b0_a_faces_file_stop_is_no_step_time() {
        let made = (1.0, action_animate_face(ActionKind::AnimateFace as u8, 2.0));
        assert_eq!(step_times([made], [], 1.5, 3.0), [3.0]);
    }

    /// `~ActionAnimateFace` 0x007D98D0 asks nothing of the face it stops (no test of the face between the player's fetch at
    /// 0x007D990A and the CALL at 0x007D9932): the stop is decided by the player's two bytes alone, and is always made.
    #[test]
    fn action_animate_face_destructor_stops_whatever_face_by_the_players_bytes_alone() {
        for skipped in [false, true] {
            for stop_on_release in [false, true] {
                let stop = action_animate_face_destructor(skipped, stop_on_release);
                assert_eq!(
                    stop,
                    FaceStop {
                        rest: false,
                        stop_voice: !skipped,
                        cancel_fade: stop_on_release,
                    }
                );
            }
        }
    }

    /// `PUSH 0x0` at 0x007D992E: the stop's first argument, the rest flag, is never set by the destructor.
    #[test]
    fn action_animate_face_destructor_stops_with_rest_clear() {
        for skipped in [false, true] {
            for stop_on_release in [false, true] {
                assert!(!action_animate_face_destructor(skipped, stop_on_release).rest);
            }
        }
    }

    /// `CMP [player+0x119], 0` / `SETZ CL` (0x007D991E-0x007D992A): the voice is stopped where the skipped byte is clear,
    /// kept where it is set.
    #[test]
    fn action_animate_face_destructor_stops_the_voice_unless_skipped() {
        assert!(action_animate_face_destructor(false, false).stop_voice);
        assert!(!action_animate_face_destructor(true, false).stop_voice);
        assert!(action_animate_face_destructor(false, true).stop_voice);
        assert!(!action_animate_face_destructor(true, true).stop_voice);
    }

    /// `~ActionSpeakLine` 0x007D9760: a cut skipped to its end (+0x1B4 set) frees its line's voice, one let go otherwise pins
    /// it to play out; its face is stopped as a face action's destructor stops it, whatever the bytes.
    #[test]
    fn action_speak_line_destructor_0x007d9760_frees_the_voice_only_of_a_cut_skipped_to_its_end() {
        for played_through in [false, true] {
            for stop_on_release in [false, true] {
                let stop = action_speak_line_destructor(played_through, stop_on_release);
                assert_eq!(stop.stop_voice, stop_on_release);
                assert_eq!(
                    stop.face,
                    action_animate_face_destructor(played_through, stop_on_release)
                );
            }
        }
    }

    /// `CMP [player+0x1B4], 0` / `JZ` at 0x007D9944: `CancelFadeOut` only where +0x1B4 is set, whatever +0x119; the
    /// skipped byte does not reach the fade.
    #[test]
    fn action_animate_face_destructor_cancels_the_fade_only_where_0x1b4_is_set() {
        for skipped in [false, true] {
            assert!(action_animate_face_destructor(skipped, true).cancel_fade);
            assert!(!action_animate_face_destructor(skipped, false).cancel_fade);
        }
    }

    /// The face's voice is stopped only with a face still playing (`StopAnimation` 0x0084EC40 answers whether it stopped
    /// one): a second face action's destructor finds the face stopped, so it stops no voice and its fade goes on as the
    /// first stop began it.
    #[test]
    fn action_animate_face_destructor_twice_stops_the_face_once() {
        let mut pose = crate::animation::face::FacePose::new([Some(0)]);
        let stop = action_animate_face_destructor(false, false);
        assert!(pose.stop_animation(true, stop.rest), "the first stops a playing face");
        let fade = pose.fade_since();
        assert!(fade.is_some());
        assert!(
            !pose.stop_animation(false, stop.rest),
            "the second finds it stopped: no voice to stop"
        );
        assert_eq!(pose.fade_since(), fade);
    }

    /// `~ActionSound` 0x007D91A0: a cut with no sound instance (+0x28 null, JZ at 0x007D91DE) stops nothing, whatever
    /// the player's +0x1B4 byte.
    #[test]
    fn action_sound_destructor_with_no_instance_stops_nothing() {
        for stop in [false, true] {
            let mut kept: Vec<(u32, bool)> = Vec::new();
            assert!(action_sound_destructor(&mut kept, stop, |s| s.1).is_empty());
            assert!(kept.is_empty());
        }
    }

    /// 0x007D9209 taken (+0x1B4 set): each instance is destroyed (`~SoundEventInstance` 0x005BA350, its stop): every
    /// sound is answered to be stopped, a loop or not, in the cut's order.
    #[test]
    fn action_sound_destructor_with_the_byte_set_stops_every_sound() {
        let mut kept = vec![(1u32, false), (2, true), (3, false)];
        assert_eq!(
            action_sound_destructor(&mut kept, true, |s| s.1),
            vec![(1, false), (2, true), (3, false)]
        );
    }

    /// 0x007D9209 not taken (+0x1B4 clear): `PinProject(true)` (CALL 0x007D9210) and no stop: no sound that ends by
    /// itself is answered, each plays out. Only the host's loops, which would not end, are stopped with the cut.
    #[test]
    fn action_sound_destructor_with_the_byte_clear_pins_and_stops_none() {
        let mut kept = vec![(1u32, false), (2, false)];
        assert!(action_sound_destructor(&mut kept, false, |s| s.1).is_empty());
        let mut kept = vec![(1u32, false), (2, true), (3, false)];
        assert_eq!(action_sound_destructor(&mut kept, false, |s| s.1), vec![(2, true)]);
    }

    /// The instance leaves the cut on both branches (`VectorRemoveValue` 0x007D91F4 before the +0x1B4 test, +0x28 zeroed
    /// at 0x007D922E after either): the cut holds none after, the pinned ones too, so a second release stops nothing
    /// and a later cut's release, with the byte set, does not reach a sound an earlier cut left playing.
    #[test]
    fn action_sound_destructor_takes_every_sound_off_the_cuts_list() {
        let mut kept = vec![(7u32, false), (8, false)];
        assert_eq!(action_sound_destructor(&mut kept, true, |s| s.1).len(), 2);
        assert!(kept.is_empty());
        assert!(action_sound_destructor(&mut kept, true, |s| s.1).is_empty());

        let mut kept = vec![(7u32, false), (8, false)];
        assert!(action_sound_destructor(&mut kept, false, |s| s.1).is_empty());
        assert!(kept.is_empty(), "pinned: playing, but the cut's no more");
        kept.push((9, false)); // the next cut's sound
        assert_eq!(action_sound_destructor(&mut kept, true, |s| s.1), vec![(9, false)]);
    }

    /// One byte decides for all of a cut's sounds: each action's destructor reads the same player's +0x1B4 (0x007D91FC),
    /// so a cut's sounds are all stopped or all left playing, never some of each.
    #[test]
    fn action_sound_destructor_decides_alike_for_every_sound() {
        let mut kept = vec![(1u32, false), (2, false), (3, false), (4, false)];
        let stopped = action_sound_destructor(&mut kept, true, |s| s.1);
        assert!(stopped.len() == 4 && kept.is_empty());
        let mut kept = vec![(1u32, false), (2, false), (3, false), (4, false)];
        let stopped = action_sound_destructor(&mut kept, false, |s| s.1);
        assert!(stopped.is_empty() && kept.is_empty());
    }

    /// `ActionMakeActiveCamera::Update` (0x007D11E0): an id of -1 (0x007D11E8) keeps the active camera, whatever it is.
    #[test]
    fn make_active_camera_keeps_the_camera_for_minus_one() {
        let ids = [10, 11, -2];
        assert_eq!(make_active_camera(Some(1), &ids, -1), Some(1));
        assert_eq!(make_active_camera(Some(0), &ids, -1), Some(0));
        assert_eq!(make_active_camera(None, &ids, -1), None);
    }

    /// `ActionMakeActiveCamera::Update` (0x007D11E0): another id replaces the camera with the first actor of that id
    /// (`FindActorById` CALL 0x007D11F4), from none too.
    #[test]
    fn make_active_camera_sets_the_first_actor_of_the_id() {
        let ids = [10, 11, 11, -2];
        assert_eq!(make_active_camera(Some(0), &ids, 11), Some(1));
        assert_eq!(make_active_camera(None, &ids, 10), Some(0));
        assert_eq!(make_active_camera(Some(1), &ids, -2), Some(3), "only -1 keeps it");
    }

    /// `ActionMakeActiveCamera::Update` (0x007D11E0): an id no actor has stores `FindActorById`'s null, clearing the camera.
    #[test]
    fn make_active_camera_clears_the_camera_for_a_missing_id() {
        assert_eq!(make_active_camera(Some(1), &[10, 11], 99), None);
        assert_eq!(make_active_camera(None, &[10, 11], 99), None);
        assert_eq!(make_active_camera(Some(0), &[], 10), None);
    }

    /// A direct step's record: PlayGad alone, the given delta and turn.
    fn direct_gad(position: Vec3, orientation: Quat) -> AppliedGad {
        AppliedGad {
            play_gad: true,
            blend_gad: false,
            extend_gad: false,
            position,
            orientation,
        }
    }

    /// `UndoAppliedGad` (0x007D10B0): only PlayGad with neither BlendGad nor ExtendGad is undone (0x007D10C3, 0x007D10CC,
    /// 0x007D10D5); every other combination leaves the actor as it is.
    #[test]
    fn undo_applied_gad_only_for_play_gad_alone() {
        let g = direct_gad(Vec3::new(1.0, 0.0, 0.0), Quat::from_yaw_pitch_roll(30.0, 0.0, 0.0));
        let (place, turn) = (Vec3::new(3.0, 3.0, 3.0), Quat::IDENTITY);
        assert!(undo_applied_gad(&g, place, turn).is_some());
        for (play_gad, blend_gad, extend_gad) in [
            (false, false, false),
            (false, true, false),
            (false, false, true),
            (true, true, false),
            (true, false, true),
            (true, true, true),
        ] {
            let g = AppliedGad {
                play_gad,
                blend_gad,
                extend_gad,
                ..g
            };
            assert!(
                undo_applied_gad(&g, place, turn).is_none(),
                "{play_gad} {blend_gad} {extend_gad}"
            );
        }
    }

    /// `UndoAppliedGad` (0x007D10B0): the place less the applied delta (`SUBPS` at 0x007D10F8), every component.
    #[test]
    fn undo_applied_gad_takes_the_delta_off_the_place() {
        let g = direct_gad(Vec3::new(1.0, -2.0, 0.5), Quat::IDENTITY);
        let (place, _) = undo_applied_gad(&g, Vec3::new(3.0, 3.0, 3.0), Quat::IDENTITY).unwrap();
        assert_eq!(place, Vec3::new(2.0, 5.0, 2.5));
    }

    /// `UndoAppliedGad` (0x007D10B0): the turn is `cur x conj(applied)`, the current turn the left operand of `Multiply`
    /// (CALL 0x007D112B), so it undoes a step that multiplied the applied turn on the right.
    #[test]
    fn undo_applied_gad_multiplies_the_conjugate_on_the_right() {
        let before = Quat::from_yaw_pitch_roll(40.0, 10.0, -5.0);
        let applied = Quat::from_yaw_pitch_roll(25.0, -15.0, 20.0);
        let g = direct_gad(Vec3::ZERO, applied);
        let (_, turn) = undo_applied_gad(&g, Vec3::ZERO, before * applied).unwrap();
        assert!(near_turn(turn, before), "{turn:?}");
        assert_eq!(turn, (before * applied) * applied.conjugate());
        let swapped = applied.conjugate() * (before * applied);
        assert!(!near_turn(turn, swapped), "the current turn is the left operand");
    }

    /// `UndoAppliedGad` (0x007D10B0) takes the turn back by `Quaternion::Conjugate` (0x004CBCB0, x, y and z negated), not the
    /// inverse: an applied turn that is not unit is not cancelled, the result scaled by its squared length.
    #[test]
    fn undo_applied_gad_uses_the_conjugate_not_the_inverse() {
        let g = direct_gad(Vec3::ZERO, Quat::from_xyzw(0.0, 0.0, 0.0, 2.0));
        let before = Quat::from_yaw_pitch_roll(40.0, 10.0, -5.0);
        let (_, turn) = undo_applied_gad(&g, Vec3::ZERO, before).unwrap();
        let doubled = Quat::from_xyzw(before.x * 2.0, before.y * 2.0, before.z * 2.0, before.w * 2.0);
        assert!(near_turn(turn, doubled), "{turn:?}");
    }

    /// Fixture for `ActionChangeVisibility::Reset` (0x007D44D0): a world with one object of `kind` in an area, its active
    /// byte and its pending deactivation as given.
    fn reset_world(
        kind: crate::world::state::object::ObjectType,
        active: bool,
        deactivating: bool,
    ) -> (crate::world::World, u32) {
        let mut w = crate::world::World::default();
        let area = w.add(
            crate::world::state::object::ObjectType::Area,
            "area",
            "area",
            w.module(),
            Vec3::ZERO,
        );
        let object = w.add(kind, "c", "c", area, Vec3::ZERO);
        let o = w.activity_mut(object).unwrap();
        o.active = active;
        o.deactivating = deactivating;
        (w, object)
    }

    /// 0x007D44E7, 0x007D44EC: a mapped creature's `IsActive` (0x00699FA0) is what `SetVisible` is given; an active creature
    /// with no deactivation pending is set visible.
    #[test]
    fn action_change_visibility_reset_0x007d44d0_an_active_creature_is_visible() {
        let (w, c) = reset_world(crate::world::state::object::ObjectType::Creature, true, false);
        assert!(action_change_visibility_reset(&w, Some(c)));
    }

    /// 0x007D44E7: a mapped creature whose active byte is clear (0x00699FA0 answers 0 at 0x00699FA7) is set not visible.
    #[test]
    fn action_change_visibility_reset_0x007d44d0_an_inactive_creature_is_not_visible() {
        let (w, c) = reset_world(crate::world::state::object::ObjectType::Creature, false, false);
        assert!(!action_change_visibility_reset(&w, Some(c)));
    }

    /// 0x007D44E7 calls `IsActive` (0x00699FA0), which also asks the pending deactivation (0x00699FA9): an active creature
    /// with one pending is set not visible.
    #[test]
    fn action_change_visibility_reset_0x007d44d0_a_pending_deactivation_is_not_visible() {
        let (w, c) = reset_world(crate::world::state::object::ObjectType::Creature, true, true);
        assert!(!action_change_visibility_reset(&w, Some(c)));
    }

    /// 0x007CFCA0 with a creature mapped (`GetMappedCreature` 0x007CDD10 non-null, 0x007CFCAE): the creature's appearance
    /// takes the level (`CAppearance::SetGore` at 0x007CFCC3), whatever names the actor's file gives it.
    #[test]
    fn action_set_gore_update_0x007cfca0_a_mapped_creatures_appearance_takes_the_level() {
        let (w, c) = reset_world(crate::world::state::object::ObjectType::Creature, true, false);
        assert_eq!(
            action_set_gore_update(&w, Some(c), "", ""),
            Some(GoreTaker::Appearance(c))
        );
        assert_eq!(
            action_set_gore_update(&w, Some(c), "", "template"),
            Some(GoreTaker::Appearance(c)),
            "not its own model"
        );
        assert_eq!(
            action_set_gore_update(&w, Some(c), "model", "template"),
            Some(GoreTaker::Appearance(c))
        );
    }

    /// 0x007CFCC3 hands the level to `CAppearance::SetGore` (0x00747C40): within 0 and 1 it is stored as given, below 0 as
    /// 0, above 1 as 1.
    #[test]
    fn action_set_gore_update_0x007cfca0_the_appearance_stores_the_level_within_0_and_1() {
        let (mut w, c) = reset_world(crate::world::state::object::ObjectType::Creature, true, false);
        for (level, stored) in [(0.25, 0.25), (-0.5, 0.0), (2.0, 1.0), (1.0, 1.0)] {
            let Some(GoreTaker::Appearance(taker)) = action_set_gore_update(&w, Some(c), "", "") else {
                panic!("the mapped creature takes it");
            };
            w.set_gore(taker, level);
            assert_eq!(w.model_state(c).unwrap().gore, stored, "level {level}");
        }
    }

    /// 0x007CFCB0 then 0x007CFCE5: an object id that names no creature (`GetCreatureById` 0x005D58C0 answers none) has
    /// `GetEntity` (0x007CF410) repeat the lookup and answer null, so nothing takes the level, not even a figure the
    /// actor's names would give.
    #[test]
    fn action_set_gore_update_0x007cfca0_an_id_that_names_no_creature_takes_nothing() {
        let (w, placeable) = reset_world(crate::world::state::object::ObjectType::Placeable, true, false);
        assert_eq!(action_set_gore_update(&w, Some(placeable), "", "template"), None);
        let missing = placeable + 1000;
        assert!(w.get(missing).is_none());
        assert_eq!(action_set_gore_update(&w, Some(missing), "", "template"), None);
    }

    /// 0x007CFCDE: an actor with no object id has `GetEntity` answer its +0x1E0, the figure `Actor::Bind` (0x007E36B0)
    /// assembles from the creature template of an actor that names no model (0x007E3889, 0x007E3902, 0x007E3941): that
    /// model takes the level (`SetModelGoreThreshold` at 0x007CFCEF).
    #[test]
    fn action_set_gore_update_0x007cfca0_an_unmapped_actors_template_figure_takes_the_level() {
        let (w, _) = reset_world(crate::world::state::object::ObjectType::Creature, true, false);
        assert_eq!(action_set_gore_update(&w, None, "", "template"), Some(GoreTaker::Model));
    }

    /// An unmapped actor that names a model has the bare model at +0x154 (0x007E38B5, 0x007E38F7) and no figure at +0x1E0,
    /// template or not (the JZ at 0x007E388D skips the template): `GetEntity` answers null and nothing takes the level.
    #[test]
    fn action_set_gore_update_0x007cfca0_an_unmapped_actor_that_names_a_model_takes_nothing() {
        let (w, _) = reset_world(crate::world::state::object::ObjectType::Creature, true, false);
        assert_eq!(action_set_gore_update(&w, None, "model", ""), None);
        assert_eq!(action_set_gore_update(&w, None, "model", "template"), None);
    }

    /// An unmapped actor with no model name and no template (+0x1D8 zero, the JZ at 0x007E3909) has no figure: nothing
    /// takes the level.
    #[test]
    fn action_set_gore_update_0x007cfca0_an_unmapped_actor_with_no_names_takes_nothing() {
        let (w, _) = reset_world(crate::world::state::object::ObjectType::Creature, true, false);
        assert_eq!(action_set_gore_update(&w, None, "", ""), None);
    }

    /// 0x007D44DD, 0x007D44F7: with nothing mapped to the actor (`GetMappedCreature` 0x007CDD10 answers none) the actor is
    /// set visible.
    #[test]
    fn action_change_visibility_reset_0x007d44d0_nothing_mapped_is_visible() {
        let (w, _) = reset_world(crate::world::state::object::ObjectType::Creature, false, false);
        assert!(action_change_visibility_reset(&w, None));
    }

    /// `GetCreatureById` (0x005D58C0, the type test at 0x005D58EF) answers none for an object that is no creature, so the
    /// actor is set visible (0x007D44F7) whatever that object's own activity.
    #[test]
    fn action_change_visibility_reset_0x007d44d0_an_object_that_is_no_creature_is_visible() {
        for (active, deactivating) in [(false, false), (true, true), (true, false)] {
            let (w, p) = reset_world(crate::world::state::object::ObjectType::Placeable, active, deactivating);
            assert!(action_change_visibility_reset(&w, Some(p)));
        }
    }

    /// `GetCreatureById` (0x005D58C0) finds no object for the id (0x005D58EA): the actor is set visible (0x007D44F7).
    #[test]
    fn action_change_visibility_reset_0x007d44d0_an_id_of_no_object_is_visible() {
        let (mut w, c) = reset_world(crate::world::state::object::ObjectType::Creature, false, false);
        w.destroy(c);
        assert!(action_change_visibility_reset(&w, Some(c)));
    }

    /// 0x007D44D0 writes nothing itself: the creature's activity is as it was after the ask (its effects are `SetVisible`'s,
    /// which it only answers for).
    #[test]
    fn action_change_visibility_reset_0x007d44d0_changes_nothing() {
        let (w, c) = reset_world(crate::world::state::object::ObjectType::Creature, true, true);
        action_change_visibility_reset(&w, Some(c));
        let o = w.activity(c).unwrap();
        assert!(o.active && o.deactivating);
    }

    /// `Actor::CreateAction` 0x007DDAA0, the jump table at 0x007DDB06/0x007DDB0D: each of the 27 cases makes the action of its
    /// own class, number for number.
    #[test]
    fn create_action_0x007ddaa0_makes_each_kind_of_its_number() {
        let cases: [(u8, ActionKind); 27] = [
            (4, ActionKind::PlayAnimation),
            (11, ActionKind::MakeActiveCamera),
            (13, ActionKind::CameraFov),
            (17, ActionKind::MoveSpline),
            (18, ActionKind::Rotate),
            (19, ActionKind::FrameBufferEffect),
            (20, ActionKind::Shake),
            (23, ActionKind::SpeakLine),
            (24, ActionKind::JumpToCamera),
            (25, ActionKind::JumpToPlace),
            (27, ActionKind::LinkToActor),
            (28, ActionKind::Headtracking),
            (31, ActionKind::Sound),
            (32, ActionKind::ChangeVisibility),
            (33, ActionKind::LightRadius),
            (34, ActionKind::LightIntensity),
            (35, ActionKind::LightColor),
            (36, ActionKind::TogglePhysics),
            (38, ActionKind::SnapToWalkmesh),
            (39, ActionKind::OrientationFollowsCurve),
            (41, ActionKind::DrawWeapon),
            (42, ActionKind::PlayMovie),
            (43, ActionKind::AutoAdjustHeight),
            (44, ActionKind::AnimateFace),
            (45, ActionKind::SetGore),
            (46, ActionKind::SetFog),
            (47, ActionKind::SkipMarker),
        ];
        for (n, kind) in cases {
            assert_eq!(ActionKind::from_number(n), Some(kind), "{n}");
        }
    }

    /// 0x007DDAFA..0x007DDB00 (`ADD EAX,-4`, `CMP EAX,0x2B`, `JA` to the null answer) and the table's default: below 4, above
    /// 47 and every gap inside make no action; of all 256 bytes exactly the 27 cases make one.
    #[test]
    fn create_action_0x007ddaa0_makes_nothing_of_any_other_byte() {
        for n in [0u8, 1, 2, 3, 48, 49, 100, 255] {
            assert_eq!(ActionKind::from_number(n), None, "outside the table: {n}");
        }
        for n in [5u8, 6, 7, 8, 9, 10, 12, 14, 15, 16, 21, 22, 26, 29, 30, 37, 40] {
            assert_eq!(ActionKind::from_number(n), None, "a gap: {n}");
        }
        let made = (0..=255u8).filter(|&n| ActionKind::from_number(n).is_some()).count();
        assert_eq!(made, ActionKind::ALL.len());
    }

    /// 0x007DDADA: the type byte read with a default of 0, so an action with no type field makes nothing and leaves the list.
    #[test]
    fn create_action_0x007ddaa0_an_action_with_no_type_makes_nothing() {
        assert_eq!(ActionKind::from_number(0), None);
        let mut list: Vec<Option<u8>> = vec![None, Some(ActionKind::Sound as u8)];
        keep_created_actions(&mut list, |x| x.unwrap_or(0));
        assert_eq!(list, [Some(ActionKind::Sound as u8)]);
    }

    /// `ActionPlayMovie::Update` 0x007CE740: not started, the movie starts only where `tLocal < 0.001` (0x007CE795) and
    /// `tLocal - dt <= 0` (0x007CE7AA); out of that window the run only moves it on (0x007CE841 -> 0x007CE80D).
    #[test]
    fn play_movie_update_starts_only_in_its_first_run_window() {
        assert_eq!(movie_step(false, 0.0, 0.1, 5.0), MovieStep::StartAndAdvance);
        assert_eq!(movie_step(false, 0.0005, 0.1, 5.0), MovieStep::StartAndAdvance);
        assert_eq!(
            movie_step(false, 0.0005, 0.0005, 5.0),
            MovieStep::StartAndAdvance,
            "tLocal - dt == 0"
        );
        assert_eq!(
            movie_step(false, 0.001, 0.1, 5.0),
            MovieStep::Advance,
            "tLocal at 0.001"
        );
        assert_eq!(
            movie_step(false, 0.0005, 0.0001, 5.0),
            MovieStep::Advance,
            "tLocal - dt > 0"
        );
        assert_eq!(movie_step(false, 2.0, 0.1, 5.0), MovieStep::Advance);
    }

    /// `ActionPlayMovie::Update` 0x007CE740: the run that starts the movie falls through to the advance (0x007CE809 ->
    /// 0x007CE80D), so it is moved on to `tLocal` in the same run, never only started.
    #[test]
    fn play_movie_update_start_also_advances() {
        assert_ne!(movie_step(false, 0.0, 0.1, 5.0), MovieStep::Start);
        assert_eq!(movie_step(false, 0.0, 0.1, 5.0), MovieStep::StartAndAdvance);
    }

    /// `ActionPlayMovie::Update` 0x007CE740: started, a run with `stop - start <= tLocal` (FCOMPP, `JP` not taken at
    /// 0x007CE85E) calls the action's Stop and returns without moving the movie on; exactly at the length stops it too.
    #[test]
    fn play_movie_update_stops_at_or_past_its_length() {
        assert_eq!(movie_step(true, 5.0, 0.1, 5.0), MovieStep::Stop);
        assert_eq!(movie_step(true, 6.0, 0.1, 5.0), MovieStep::Stop);
    }

    /// `ActionPlayMovie::Update` 0x007CE740: started, a run before its length moves the movie on (slot 0x24 at 0x007CE82C)
    /// and does not stop it, the start window not looked at again.
    #[test]
    fn play_movie_update_advances_before_its_length() {
        assert_eq!(movie_step(true, 2.0, 0.1, 5.0), MovieStep::Advance);
        assert_eq!(movie_step(true, 4.999, 0.1, 5.0), MovieStep::Advance);
        assert_eq!(movie_step(true, 0.0, 0.1, 5.0), MovieStep::Advance, "not started again");
    }

    /// `ActionPlayMovie::ActionPlayMovie` 0x007DCF20: a name with an extension has a '.', so `find('.')` is at least 0 and
    /// the `JGE` at 0x007DCFBA skips the append: the name is asked for as written.
    #[test]
    fn action_play_movie_0x007dcf20_keeps_a_name_with_an_extension() {
        assert_eq!(action_play_movie("intro.bik"), "intro.bik");
        assert_eq!(action_play_movie("intro.BIK"), "intro.BIK");
        assert_eq!(action_play_movie("intro.wmv"), "intro.wmv");
    }

    /// `ActionPlayMovie::ActionPlayMovie` 0x007DCF20: `find('.', 0)` (0x007DCFB3) searches the whole name, so a '.' at its
    /// start or in its middle also means nothing is appended.
    #[test]
    fn action_play_movie_0x007dcf20_counts_a_dot_anywhere() {
        assert_eq!(action_play_movie("a.b_c"), "a.b_c");
        assert_eq!(action_play_movie(".intro"), ".intro");
        assert_eq!(action_play_movie("intro."), "intro.");
    }

    /// `ActionPlayMovie::ActionPlayMovie` 0x007DCF20: with no '.' (`find` below 0 at 0x007DCFBA), ".bik" (0x00B235F8) is
    /// appended to the end (operator+ at 0x007DCFC8, assigned back at 0x007DCFD5).
    #[test]
    fn action_play_movie_0x007dcf20_appends_the_extension_to_a_bare_name() {
        assert_eq!(action_play_movie("intro"), format!("intro{MOVIE_EXTENSION}"));
        assert_eq!(MOVIE_EXTENSION, ".bik");
    }

    /// `ActionPlayMovie::ActionPlayMovie` 0x007DCF20: an empty name (the read's default at 0x00ADEF14) has no '.', so it
    /// becomes the bare extension.
    #[test]
    fn action_play_movie_0x007dcf20_makes_an_empty_name_the_bare_extension() {
        assert_eq!(action_play_movie(""), MOVIE_EXTENSION);
    }

    /// `ActionPlayMovie::ActionPlayMovie` 0x007DCF20 clears the started byte (+0x44, 0x007DD031): an action that was just
    /// made starts on its first run inside the window (`ActionPlayMovie::Update` 0x007CE740).
    #[test]
    fn action_play_movie_0x007dcf20_begins_not_started() {
        assert_eq!(movie_step(false, 0.0, 0.1, 5.0), MovieStep::StartAndAdvance);
    }

    /// `ActionPlayMovie::ActionPlayMovie` 0x007DCF20 writes nothing to +0x8: a movie action keeps the file's stop as
    /// `Action::Action` 0x007DA530 read it, unlike a spoken line (0x007DC3EC).
    #[test]
    fn action_play_movie_0x007dcf20_keeps_the_files_stop() {
        assert_eq!(action_speak_line(ActionKind::PlayMovie as u8, 5.0), 5.0);
        assert_eq!(
            action_speak_line(ActionKind::SpeakLine as u8, 5.0),
            ACTION_SPEAK_LINE_STOP
        );
    }
}

/// Contracts of the cutscene player, through core's public API (the exe's address in each name).
#[cfg(test)]
mod cutscene_tests {
    use crate::conversation::cutscene::actions::ActionKind;
    use crate::conversation::cutscene::actions::LookPlace;
    use crate::conversation::cutscene::actions::action_speak_line_update;
    use crate::conversation::cutscene::actions::animate_face_starts;
    use crate::conversation::cutscene::actions::apply_look_at_height;
    use crate::conversation::cutscene::actions::make_active_camera;
    use crate::conversation::cutscene::actions::speak_line_starts;
    use crate::conversation::cutscene::actor::LOOK_AT_HEIGHT;
    use crate::conversation::cutscene::actor_list::HENCHMAN_TARGET;
    use crate::conversation::cutscene::actor_list::actor_dependencies;
    use crate::conversation::cutscene::tests_support::Act;
    use crate::conversation::cutscene::tests_support::BYSTANDER;
    use crate::conversation::cutscene::tests_support::HENCHMAN;
    use crate::conversation::cutscene::tests_support::OTHER_KIND;
    use crate::conversation::cutscene::tests_support::act;
    use crate::conversation::cutscene::tests_support::apply;
    use crate::conversation::cutscene::tests_support::look;
    use crate::math::Vec3;

    /// `ActionSpeakLine::Update` (0x007CF840): the text its first run hands `SetSubtitle` (CALL 0x007CFA94) is the line's
    /// (`LocString::GetText` of +0x70, 0x007CFA32), empty for a line with no string reference.
    #[test]
    fn action_speak_line_update_0x007cf840_gives_the_subtitle_the_lines_text() {
        assert_eq!(action_speak_line_update(321), Some(321));
        // No string reference: the empty text, which shows nothing in place of the line before.
        assert_eq!(action_speak_line_update(u32::MAX), None);
    }

    /// ActionSpeakLine::Update 0x007CF840 (0x007CF877..0x007CF8B1): the voice starts only at a run within 0.001 s of the action's
    /// start that follows one at or before it.
    #[test]
    fn action_speak_line_update_starts_the_voice_only_at_its_first_moment() {
        assert!(speak_line_starts(0.0, 0.033), "the run at the action's start");
        assert!(speak_line_starts(0.0005, 0.033), "within 0.001 s of it");
        assert!(!speak_line_starts(0.001, 0.033), "0.001 s in is too late");
        assert!(!speak_line_starts(0.2, 0.033), "a line first run later never sounds");
        assert!(
            !speak_line_starts(0.0005, 0.0001),
            "the run before was already inside the action"
        );
    }

    /// ActionAnimateFace::Update 0x007CE9A0 (0x007CE9B3, 0x007CE9C8, 0x007CE9DA): the face begins only at its first run, within
    /// 0.001 s of the action's start after a run at or before it; any later run takes the seek path,
    /// which never acts (the player's state 5, 0x007CEA56), so a face first run late never plays.
    #[test]
    fn action_animate_face_update_begins_the_face_only_at_its_first_run() {
        /// Fixture: a frame's seconds since the run before.
        const FRAME: f32 = 0.033;
        /// Fixture: a first run well into the action.
        const LATE: f32 = 0.2;
        /// Fixture: a run within the 0.001 s window.
        const INSIDE: f32 = 0.0005;
        /// Fixture: a step shorter than `INSIDE`, so the run before was inside the action too.
        const SHORT: f32 = 0.0001;
        assert!(animate_face_starts(0.0, FRAME), "the run at the action's start");
        assert!(!animate_face_starts(LATE, FRAME), "a face first run later never plays");
        assert!(
            !animate_face_starts(INSIDE, SHORT),
            "the run before was already inside it"
        );
    }

    /// ActionAnimateFace::Update 0x007CE9A0: the window's edges. `local` is held as a float and compared as a double with
    /// 0.001 (FCOM at 0x007CE9A5, JP at 0x007CE9B3), so a local of 0.001 f32 (just above the double) is outside it; `local -
    /// dt` of exactly zero is inside it (TEST AH, 0x41 at 0x007CE9C5 takes equality as at or below), a hair above is not.
    #[test]
    fn action_animate_face_update_window_edges() {
        /// Fixture: a run inside the window.
        const INSIDE: f32 = 0.0009;
        assert!(
            !animate_face_starts(0.001, 0.001),
            "0.001 as a float is past the double 0.001"
        );
        assert!(
            animate_face_starts(INSIDE, INSIDE),
            "local - dt of zero is at the start"
        );
        assert!(
            !animate_face_starts(INSIDE, INSIDE / 2.0),
            "the run before already inside the action"
        );
        assert!(animate_face_starts(0.0, 0.0), "a run of no time at the start");
    }

    /// Actor::Advance 0x007DA40F: with the step's flag clear (a seek) the actions whose slot 0x18 answers true (0x00B232E0, 0x00B23608,
    /// 0x00B231F0, 0x00B232B8: AnimateFace, PlayMovie, Sound, SpeakLine) are not updated; the base's answers false.
    #[test]
    fn actor_advance_skips_the_four_kinds_that_skip_when_seeking() {
        use crate::conversation::cutscene::actions::ActionKind;
        use crate::conversation::cutscene::actor::skips_when_seeking;
        let skipped: Vec<ActionKind> = ActionKind::ALL
            .into_iter()
            .filter(|k| skips_when_seeking(*k as u8))
            .collect();
        assert_eq!(
            skipped,
            [
                ActionKind::SpeakLine,
                ActionKind::Sound,
                ActionKind::PlayMovie,
                ActionKind::AnimateFace
            ]
        );
    }

    /// When a stage camera names secondary places, each shall be the text between spaces, an empty part left out, and a
    /// backslash or a colon shall not cut a tag. [Stage::GetCameraPose 0x007D1EA0: the Split at 0x007D2117 with the literal
    /// at 0x00AF0CA4; ECString::Split 0x004C4C20]
    #[test]
    fn a_stage_cameras_secondary_places_are_its_text_cut_at_spaces_alone() {
        use crate::conversation::cutscene::actions::look_at_seconds;
        let tags = |names: &'static str| look_at_seconds(names).collect::<Vec<_>>();
        assert_eq!(tags("a b"), ["a", "b"]);
        assert_eq!(tags(" a  b "), ["a", "b"], "empty parts are left out");
        assert_eq!(tags("a\\b c:d"), ["a\\b", "c:d"], "a backslash or a colon does not cut");
        assert!(tags("").is_empty());
    }

    /// ApplyLookAtHeight 0x007DE060 (0x007DE0A0..0x007DE1B7, the loop back): over the places an actor jumped to, each ground delta, and for type 1 the
    /// actor's height less 1.75, divided by their count; a place no actor jumped to counts for nothing; none at all adds 0.
    #[test]
    fn apply_look_at_height_averages_the_places_actors_jumped_to() {
        use crate::conversation::cutscene::actions::LookPlace;
        use crate::conversation::cutscene::actions::apply_look_at_height;
        let places = [
            LookPlace {
                ground_delta: 0.5,
                actor_height: Some(2.25),
            },
            LookPlace {
                ground_delta: 100.0,
                actor_height: None,
            },
            LookPlace {
                ground_delta: -0.5,
                actor_height: Some(1.75),
            },
        ];
        assert!((apply_look_at_height(3, &places) - 0.0).abs() < 1e-6);
        assert!((apply_look_at_height(1, &places) - 0.25).abs() < 1e-6);
        assert_eq!(apply_look_at_height(1, &[]), 0.0);
    }

    /// A place with the ground `delta` that an actor of `height` jumped to, or none did.
    fn look_place(delta: f32, height: Option<f32>) -> LookPlace {
        LookPlace {
            ground_delta: delta,
            actor_height: height,
        }
    }

    /// ApplyLookAtHeight 0x007DE060: each place an actor jumped to adds its ground delta and counts once (0x007DE0D1,
    /// 0x007DE1A1); the lift is the sum over the count (0x007DE1D1..0x007DE1DD).
    #[test]
    fn apply_look_at_height_0x007de060_averages_the_ground_deltas_of_the_places_counted() {
        let h = Some(LOOK_AT_HEIGHT);
        assert_eq!(apply_look_at_height(3, &[look_place(1.0, h), look_place(3.0, h)]), 2.0);
        assert_eq!(apply_look_at_height(3, &[look_place(-1.5, h)]), -1.5);
        assert_eq!(
            apply_look_at_height(3, &[look_place(1.0, h), look_place(2.0, h), look_place(6.0, h)]),
            3.0
        );
    }

    /// ApplyLookAtHeight 0x007DE060 (CMP [ECX],1 at 0x007DE0B3 and 0x007DE181, FSUB double [0x00AF7EF0]): only type 1 adds
    /// each counted actor's height less 1.75; type 3 takes the ground alone.
    #[test]
    fn apply_look_at_height_0x007de060_type_1_adds_the_actors_height_over_the_look_at_height() {
        let places = [
            look_place(1.0, Some(LOOK_AT_HEIGHT + 2.0)),
            look_place(3.0, Some(LOOK_AT_HEIGHT - 1.0)),
        ];
        assert_eq!(apply_look_at_height(1, &places), (1.0 + 2.0 + 3.0 - 1.0) / 2.0);
        assert_eq!(apply_look_at_height(3, &places), 2.0);
        assert_eq!(apply_look_at_height(1, &[look_place(0.0, Some(LOOK_AT_HEIGHT))]), 0.0);
    }

    /// ApplyLookAtHeight 0x007DE060 (JZ 0x007DE0D9, JZ 0x007DE1A6): a place no actor jumped to adds nothing and is not
    /// counted, so it does not dilute the average, wherever it stands.
    #[test]
    fn apply_look_at_height_0x007de060_a_place_no_actor_jumped_to_counts_for_nothing() {
        let h = Some(LOOK_AT_HEIGHT + 1.0);
        assert_eq!(
            apply_look_at_height(1, &[look_place(100.0, None), look_place(2.0, h)]),
            3.0
        );
        assert_eq!(
            apply_look_at_height(1, &[look_place(2.0, h), look_place(100.0, None)]),
            3.0
        );
        assert_eq!(
            apply_look_at_height(3, &[look_place(2.0, h), look_place(-7.0, None), look_place(4.0, h)]),
            3.0
        );
    }

    /// ApplyLookAtHeight 0x007DE060 (JBE 0x007DE1E5): with no place an actor jumped to the count is 0 and the lift is the
    /// untouched sum, 0, whatever the places' ground.
    #[test]
    fn apply_look_at_height_0x007de060_no_place_counted_lifts_nothing() {
        for kind in [1, 3] {
            assert_eq!(apply_look_at_height(kind, &[]), 0.0);
            assert_eq!(
                apply_look_at_height(kind, &[look_place(5.0, None), look_place(-2.0, None)]),
                0.0
            );
        }
    }

    /// ApplyLookAtHeight 0x007DE060 takes the jumped actor's GetHeight: one with no record lifts a type 1 camera by its ground
    /// delta alone (1.75 less 1.75), one with a record by its height less 1.75 too.
    #[test]
    fn get_height_0x007ce5e0_an_actor_with_no_record_adds_only_its_ground_delta() {
        use crate::conversation::cutscene::actions::LookPlace;
        use crate::conversation::cutscene::actions::apply_look_at_height;
        use crate::conversation::cutscene::actor::get_height;
        let place = |record| LookPlace {
            ground_delta: 0.5,
            actor_height: Some(get_height(record)),
        };
        assert!((apply_look_at_height(1, &[place(None)]) - 0.5).abs() < 1e-6);
        assert!((apply_look_at_height(1, &[place(Some(2.25))]) - 1.0).abs() < 1e-6);
    }

    /// Its callers through FindActorById 0x007D0470: `CollectDependencies` (0x007D7180) adds the first actor of a shared id and
    /// nothing for an id no actor has; `ActionMakeActiveCamera::Update` (0x007D11E0) clears the camera on an id no actor has.
    #[test]
    fn find_actor_by_id_callers_take_the_first_and_drop_a_missing_id() {
        let ids = [10, 11, 11];
        let deps = actor_dependencies(&ids, &[Some(11), None, None], &[vec![99, 10], vec![], vec![]]);
        assert_eq!(deps[0], vec![1, 0]);
        assert_eq!(make_active_camera(Some(2), &ids, 99), None);
        assert_eq!(make_active_camera(Some(0), &ids, 11), Some(1));
    }

    /// ApplyLookAtPitch 0x007DE220 (0x007DE35C..0x007DE439): the camera's z gains d * (heightA / 1.75) - d + groundDeltaA, d being its
    /// z less place A's; its turn is multiplied by the pitch atan(vertical / horizontal) about its own X axis.
    #[test]
    fn apply_look_at_pitch_lifts_the_camera_and_tilts_it_toward_the_place() {
        use crate::conversation::cutscene::actions::PitchPlaces;
        use crate::conversation::cutscene::actions::apply_look_at_pitch;
        use crate::math::Quat;
        // A camera 2 m above place A, looking along +y; place B 10 m ahead. Actor A is as tall as the default, so the height
        // lift is only the ground delta; B's actor is 2.75 m, so the vertical part is 1 m less the lift of 0.5.
        let places = PitchPlaces {
            height_a: 1.75,
            ground_delta_a: 0.5,
            ground_delta_b: 0.0,
            height_b: 2.75,
            place_a: Vec3::new(0.0, 0.0, 0.0),
            place_b: Vec3::new(0.0, 10.0, 0.0),
        };
        let (position, turn) = apply_look_at_pitch(Vec3::new(0.0, 0.0, 2.0), Quat::IDENTITY, &places);
        assert!((position.z - 2.5).abs() < 1e-5, "{position:?}");
        let expected = (0.5f32 / 10.0).atan();
        let forward = turn.rotate(Vec3::new(0.0, 1.0, 0.0));
        assert!((forward.z.asin() - expected).abs() < 1e-4, "{forward:?}");
        // The height of A scales the camera's height over it: a 3.5 m actor doubles d.
        let tall = PitchPlaces {
            height_a: 3.5,
            ground_delta_a: 0.0,
            ..places
        };
        let (position, _) = apply_look_at_pitch(Vec3::new(0.0, 0.0, 2.0), Quat::IDENTITY, &tall);
        assert!((position.z - 4.0).abs() < 1e-5, "{position:?}");
    }

    /// Places for the ApplyLookAtPitch 0x007DE220 tests: both actors of the default height, no ground deltas, A at the
    /// origin and B 10 m along +y.
    fn pitch_places() -> crate::conversation::cutscene::actions::PitchPlaces {
        use crate::conversation::cutscene::actor::LOOK_AT_HEIGHT;
        crate::conversation::cutscene::actions::PitchPlaces {
            height_a: LOOK_AT_HEIGHT,
            ground_delta_a: 0.0,
            ground_delta_b: 0.0,
            height_b: LOOK_AT_HEIGHT,
            place_a: Vec3::new(0.0, 0.0, 0.0),
            place_b: Vec3::new(0.0, 10.0, 0.0),
        }
    }

    /// Whether two quaternions are the same within 1e-5, component by component.
    fn quat_near(a: crate::math::Quat, b: crate::math::Quat) -> bool {
        a.to_array().iter().zip(b.to_array()).all(|(x, y)| (x - y).abs() < 1e-5)
    }

    /// ApplyLookAtPitch 0x007DE220 writes only the camera's z (+0x58, 0x007DE430): its x and y come back as they went in.
    #[test]
    fn apply_look_at_pitch_0x007de220_keeps_the_cameras_x_and_y() {
        use crate::conversation::cutscene::actions::PitchPlaces;
        use crate::conversation::cutscene::actions::apply_look_at_pitch;
        use crate::math::Quat;
        let places = PitchPlaces {
            height_a: 3.5,
            ground_delta_a: 0.5,
            height_b: 3.0,
            ..pitch_places()
        };
        let (position, _) = apply_look_at_pitch(Vec3::new(1.5, -2.5, 3.0), Quat::from_rotation_z(0.4), &places);
        assert_eq!((position.x, position.y), (1.5, -2.5));
        assert!((position.z - 3.0).abs() > 0.1, "{position:?}");
    }

    /// 0x007DE31C..0x007DE387: the camera's z gains d * (heightA / 1.75) - d + groundDeltaA, d its z less place A's world z.
    #[test]
    fn apply_look_at_pitch_0x007de220_lifts_the_camera_by_as_height_over_1_75_and_as_ground_delta() {
        use crate::conversation::cutscene::actions::PitchPlaces;
        use crate::conversation::cutscene::actions::apply_look_at_pitch;
        use crate::conversation::cutscene::actor::LOOK_AT_HEIGHT;
        use crate::math::Quat;
        let at = Vec3::new(0.0, 0.0, 3.0);
        // d is 2 (A at z 1): a default-height actor lifts by the ground delta alone.
        let even = PitchPlaces {
            ground_delta_a: 0.25,
            place_a: Vec3::new(0.0, 0.0, 1.0),
            ..pitch_places()
        };
        let (position, _) = apply_look_at_pitch(at, Quat::IDENTITY, &even);
        assert!((position.z - 3.25).abs() < 1e-6, "{position:?}");
        // An actor twice the height doubles d: 2 * 2 - 2 + 0.25.
        let tall = PitchPlaces {
            height_a: LOOK_AT_HEIGHT * 2.0,
            ..even
        };
        let (position, _) = apply_look_at_pitch(at, Quat::IDENTITY, &tall);
        assert!((position.z - 5.25).abs() < 1e-6, "{position:?}");
        // Half the height halves it: 2 * 0.5 - 2 + 0.25.
        let short = PitchPlaces {
            height_a: LOOK_AT_HEIGHT / 2.0,
            ..even
        };
        let (position, _) = apply_look_at_pitch(at, Quat::IDENTITY, &short);
        assert!((position.z - 2.25).abs() < 1e-6, "{position:?}");
    }

    /// 0x007DE27C, 0x007DE295: the lift is A's actor's height and A's ground delta; B's ground delta and height do not move the
    /// camera, and an actor with no record (`GetHeight` 0x007CE5E0's default) scales d by one.
    #[test]
    fn apply_look_at_pitch_0x007de220_lifts_by_as_ground_delta_not_bs() {
        use crate::conversation::cutscene::actions::PitchPlaces;
        use crate::conversation::cutscene::actions::apply_look_at_pitch;
        use crate::conversation::cutscene::actor::get_height;
        use crate::math::Quat;
        let at = Vec3::new(0.0, 0.0, 2.0);
        let b_only = PitchPlaces {
            height_a: get_height(None),
            ground_delta_b: 0.75,
            height_b: 4.0,
            ..pitch_places()
        };
        let (position, _) = apply_look_at_pitch(at, Quat::IDENTITY, &b_only);
        assert!((position.z - 2.0).abs() < 1e-6, "{position:?}");
        let a_only = PitchPlaces {
            ground_delta_a: 0.75,
            ..b_only
        };
        let (position, _) = apply_look_at_pitch(at, Quat::IDENTITY, &a_only);
        assert!((position.z - 2.75).abs() < 1e-6, "{position:?}");
    }

    /// 0x007DE3AB..0x007DE3F8: the pitch is atan(vertical / horizontal), vertical heightB - 1.75 + groundDeltaB less the
    /// lift; the camera's forward comes to that angle above the horizontal.
    #[test]
    fn apply_look_at_pitch_0x007de220_pitches_by_the_atan_of_bs_rise_less_the_lift_over_the_distance() {
        use crate::conversation::cutscene::actions::PitchPlaces;
        use crate::conversation::cutscene::actions::apply_look_at_pitch;
        use crate::conversation::cutscene::actor::LOOK_AT_HEIGHT;
        use crate::math::Quat;
        // The camera at A, so the lift is A's ground delta, 0.25; B's actor rises 1 over the default and its ground 0.5.
        let places = PitchPlaces {
            ground_delta_a: 0.25,
            ground_delta_b: 0.5,
            height_b: LOOK_AT_HEIGHT + 1.0,
            ..pitch_places()
        };
        let (_, turn) = apply_look_at_pitch(Vec3::new(0.0, 0.0, 0.0), Quat::IDENTITY, &places);
        let expected = (1.25f32 / 10.0).atan();
        let forward = turn.y_axis();
        assert!((forward.z.asin() - expected).abs() < 1e-5, "{forward:?}");
        assert!(forward.x.abs() < 1e-6, "{forward:?}");
        // A lift above B's rise pitches down.
        let down = PitchPlaces {
            ground_delta_a: 2.25,
            ..places
        };
        let (_, turn) = apply_look_at_pitch(Vec3::new(0.0, 0.0, 0.0), Quat::IDENTITY, &down);
        let expected = (-0.75f32 / 10.0).atan();
        assert!((turn.y_axis().z.asin() - expected).abs() < 1e-5, "{:?}", turn.y_axis());
    }

    /// 0x007DE356 before 0x007DE430: the horizontal is measured from the camera's position before its lift. With a camera
    /// already pitched, its forward has a z, so the lifted position would project differently.
    #[test]
    fn apply_look_at_pitch_0x007de220_measures_the_horizontal_from_the_unlifted_camera() {
        use crate::conversation::cutscene::actions::PitchPlaces;
        use crate::conversation::cutscene::actions::apply_look_at_pitch;
        use crate::conversation::cutscene::actor::LOOK_AT_HEIGHT;
        use crate::math::Quat;
        let a = 0.3f32;
        let orientation = Quat::from_rotation_x(a);
        // d is 2 and A twice the default height: a lift of 2. B rises 3, so the vertical is 1.
        let places = PitchPlaces {
            height_a: LOOK_AT_HEIGHT * 2.0,
            height_b: LOOK_AT_HEIGHT + 3.0,
            ..pitch_places()
        };
        let (position, turn) = apply_look_at_pitch(Vec3::new(0.0, 0.0, 2.0), orientation, &places);
        assert!((position.z - 4.0).abs() < 1e-5, "{position:?}");
        // From the old position the vector to B is (0, 10, -2); along the forward (0, cos a, sin a) that is
        // 10 cos a - 2 sin a, whose horizontal part is that times cos a.
        let horizontal = (10.0 * a.cos() - 2.0 * a.sin()) * a.cos();
        let angle = (1.0 / horizontal).atan();
        let expected = Quat::from_axis_angle(orientation.x_axis(), angle) * orientation;
        assert!(quat_near(turn, expected), "{turn:?} {expected:?}");
        // From the lifted position (z 4) it would be 10 cos a - 4 sin a: a different turn.
        let lifted = ((10.0 * a.cos() - 4.0 * a.sin()) * a.cos()).recip().atan();
        let wrong = Quat::from_axis_angle(orientation.x_axis(), lifted) * orientation;
        assert!(!quat_near(turn, wrong), "{turn:?}");
    }

    /// `Vector3::ProjectOnto` 0x0076EA20 onto `GetYAxis` 0x004CBD30: only the part of the way to B along the camera's forward
    /// counts, so B set aside sideways pitches the camera the same.
    #[test]
    fn apply_look_at_pitch_0x007de220_counts_only_the_way_to_b_along_the_cameras_forward() {
        use crate::conversation::cutscene::actions::PitchPlaces;
        use crate::conversation::cutscene::actions::apply_look_at_pitch;
        use crate::conversation::cutscene::actor::LOOK_AT_HEIGHT;
        use crate::math::Quat;
        let ahead = PitchPlaces {
            height_b: LOOK_AT_HEIGHT + 1.0,
            ..pitch_places()
        };
        let aside = PitchPlaces {
            place_b: Vec3::new(5.0, 10.0, 0.0),
            ..ahead
        };
        let at = Vec3::new(0.0, 0.0, 0.0);
        let (_, straight) = apply_look_at_pitch(at, Quat::IDENTITY, &ahead);
        let (_, sideways) = apply_look_at_pitch(at, Quat::IDENTITY, &aside);
        assert!(quat_near(straight, sideways), "{straight:?} {sideways:?}");
        // The pitch is that of 10 m, not of the 11.18 m to B.
        assert!((straight.y_axis().z.asin() - 0.1f32.atan()).abs() < 1e-5);
    }

    /// 0x007DE405..0x007DE44F: the new turn is `FromAxisAngle` 0x004CBC40 about the camera's own X axis (`GetXAxis`
    /// 0x004CBCE0) by the pitch, multiplied on the left of the old turn (`Multiply` 0x004CB640, the pitch first). A camera
    /// turned in yaw pitches up about its own right, not the world's +x.
    #[test]
    fn apply_look_at_pitch_0x007de220_puts_the_pitch_about_the_cameras_own_x_on_the_left() {
        use crate::conversation::cutscene::actions::PitchPlaces;
        use crate::conversation::cutscene::actions::apply_look_at_pitch;
        use crate::conversation::cutscene::actor::LOOK_AT_HEIGHT;
        use crate::math::Quat;
        let orientation = Quat::from_rotation_z(0.7);
        let forward = orientation.y_axis();
        let places = PitchPlaces {
            height_b: LOOK_AT_HEIGHT + 1.0,
            place_b: forward * 10.0,
            ..pitch_places()
        };
        let (_, turn) = apply_look_at_pitch(Vec3::new(0.0, 0.0, 0.0), orientation, &places);
        let angle = 0.1f32.atan();
        let pitch = Quat::from_axis_angle(orientation.x_axis(), angle);
        assert!(quat_near(turn, pitch * orientation), "{turn:?}");
        assert!(!quat_near(turn, orientation * pitch), "the order matters for these two");
        let tilted = turn.y_axis();
        assert!((tilted.z.asin() - angle).abs() < 1e-5, "{tilted:?}");
        // The heading stays the camera's: its forward's x and y keep their ratio.
        assert!((tilted.x * forward.y - tilted.y * forward.x).abs() < 1e-5, "{tilted:?}");
    }

    /// A vertical of nothing (B's actor of the default height, no ground deltas, the camera at A's height): a pitch of 0
    /// leaves the turn as it was.
    #[test]
    fn apply_look_at_pitch_0x007de220_with_nothing_to_rise_keeps_the_turn() {
        use crate::conversation::cutscene::actions::apply_look_at_pitch;
        use crate::math::Quat;
        let orientation = Quat::from_rotation_z(0.7);
        let (position, turn) = apply_look_at_pitch(Vec3::new(0.0, 0.0, 0.0), orientation, &pitch_places());
        assert!(quat_near(turn, orientation), "{turn:?}");
        assert_eq!(position, Vec3::new(0.0, 0.0, 0.0));
    }

    /// 0x007DE3AB..0x007DE3FD: `heightB - 1.75 + groundDeltaB` is worked wide and rounded to a float once (0x007DE3B9), not
    /// after each step; the vertical over the float horizontal is rounded to a float (0x007DE3F0) and its arctangent, worked
    /// wide, to a float (0x007DE3FD). A height of 0.1 and a ground delta of 1.65: as floats 0.1 - 1.75 rounds to -1.65 and
    /// the sum is 0, no pitch; worked wide it is -3 * 2^-27, and the camera pitches down by that over the 10 m.
    #[test]
    fn apply_look_at_pitch_0x007de220_rounds_bs_rise_once_and_the_quotient_before_the_arctangent() {
        use crate::conversation::cutscene::actions::PitchPlaces;
        use crate::conversation::cutscene::actions::apply_look_at_pitch;
        use crate::conversation::cutscene::actor::LOOK_AT_HEIGHT;
        use crate::math::Quat;
        let (height_b, ground_delta_b) = (0.1f32, 1.65f32);
        assert_eq!(
            (height_b - LOOK_AT_HEIGHT) + ground_delta_b,
            0.0,
            "a float at each step loses it"
        );
        let places = PitchPlaces {
            ground_delta_b,
            height_b,
            ..pitch_places()
        };
        let (_, turn) = apply_look_at_pitch(Vec3::new(0.0, 0.0, 0.0), Quat::IDENTITY, &places);
        let rise = -3.0 * 2.0f32.powi(-27);
        let angle = f64::from((f64::from(rise) / 10.0) as f32).atan() as f32;
        let expected = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), angle);
        assert!(turn.x < 0.0, "{turn:?}");
        assert_eq!((turn.x, turn.w), (expected.x, expected.w), "{turn:?}");
    }

    /// CutscenePlayer::ApplyHenchmanActions 0x007DF120, the first loop: the henchman's animations from the last down to index 1 are
    /// removed (0x007DF193), the action at 0 is never examined (0x007DF1AC), and an action of another type stays.
    #[test]
    fn apply_henchman_actions_removes_later_animations_and_keeps_the_first() {
        let other = Act {
            kind: OTHER_KIND,
            target: 0,
            tag: 'b',
        };
        let mut actors = vec![
            vec![
                act(ActionKind::PlayAnimation, 'a'),
                other.clone(),
                act(ActionKind::PlayAnimation, 'c'),
            ],
            vec![act(ActionKind::PlayAnimation, 'd'), act(ActionKind::PlayAnimation, 'e')],
        ];
        let bystander = actors[BYSTANDER].clone();
        apply(&mut actors, HENCHMAN, &[]);
        assert_eq!(actors[HENCHMAN], [act(ActionKind::PlayAnimation, 'a'), other]);
        assert_eq!(actors[BYSTANDER], bystander, "no other actor's animations are touched");
        let mut alone = vec![vec![act(ActionKind::PlayAnimation, 'a')]];
        apply(&mut alone, HENCHMAN, &[]);
        assert_eq!(
            alone[HENCHMAN],
            [act(ActionKind::PlayAnimation, 'a')],
            "0x007DF155: a list of one is skipped"
        );
    }

    /// Fixture: a type byte `CreateAction` 0x007DDAA0's switch has no case for.
    const UNMADE_KIND: u8 = 5;

    /// 0x007DF155, 0x007DF1AA: the strip stops before index 0, so an animation first in the list stays whatever follows, and a
    /// list of one action is not walked at all.
    #[test]
    fn apply_henchman_actions_0x007df120_never_examines_the_henchmans_first_action() {
        let mut actors = vec![vec![
            act(ActionKind::PlayAnimation, 'a'),
            act(ActionKind::PlayAnimation, 'b'),
            act(ActionKind::PlayAnimation, 'c'),
        ]];
        apply(&mut actors, HENCHMAN, &[]);
        assert_eq!(actors[HENCHMAN], [act(ActionKind::PlayAnimation, 'a')]);
        let mut alone = vec![vec![act(ActionKind::PlayAnimation, 'a')]];
        apply(&mut alone, HENCHMAN, &[]);
        assert_eq!(alone[HENCHMAN], [act(ActionKind::PlayAnimation, 'a')]);
    }

    /// The strip reads only the henchman's list (+0x22C): another actor's animations, its first or later, all stay; with the
    /// henchman second in the list, the first actor's are kept too.
    #[test]
    fn apply_henchman_actions_0x007df120_strips_animations_only_from_the_henchman() {
        let other = vec![act(ActionKind::PlayAnimation, 'a'), act(ActionKind::PlayAnimation, 'b')];
        let mut actors = vec![
            other.clone(),
            vec![act(ActionKind::SpeakLine, 'c'), act(ActionKind::PlayAnimation, 'd')],
        ];
        apply(&mut actors, BYSTANDER, &[]);
        assert_eq!(actors[HENCHMAN], other);
        assert_eq!(actors[BYSTANDER], [act(ActionKind::SpeakLine, 'c')]);
    }

    /// `Actor::AddAction` 0x007DEAC0 pushes only what `CreateAction` 0x007DDAA0 made (0x007DEAD6): a template action of a type its
    /// switch has no case for is not added, and the ones around it still are, in order.
    #[test]
    fn apply_henchman_actions_0x007df120_adds_no_template_action_create_action_makes_nothing_of() {
        assert_eq!(ActionKind::from_number(UNMADE_KIND), None);
        let unmade = Act {
            kind: UNMADE_KIND,
            target: 0,
            tag: 'x',
        };
        let mut actors = vec![vec![act(ActionKind::SpeakLine, 'a')]];
        apply(
            &mut actors,
            HENCHMAN,
            &[act(ActionKind::Rotate, 'b'), unmade, act(ActionKind::Sound, 'c')],
        );
        assert_eq!(
            actors[HENCHMAN],
            [
                act(ActionKind::SpeakLine, 'a'),
                act(ActionKind::Rotate, 'b'),
                act(ActionKind::Sound, 'c')
            ]
        );
    }

    /// 0x007DF2D8: the henchman's walk runs down to index 0, so a head-tracking action aimed at 0xEE6B2800 goes wherever it sits,
    /// first, among its own or among the template's; the others keep their order.
    #[test]
    fn apply_henchman_actions_0x007df120_removes_every_henchman_aimed_look_from_the_henchman() {
        let mut actors = vec![vec![
            look(HENCHMAN_TARGET, 'a'),
            act(ActionKind::SpeakLine, 'b'),
            look(HENCHMAN_TARGET, 'c'),
        ]];
        apply(
            &mut actors,
            HENCHMAN,
            &[look(HENCHMAN_TARGET, 'd'), act(ActionKind::Sound, 'e')],
        );
        assert_eq!(
            actors[HENCHMAN],
            [act(ActionKind::SpeakLine, 'b'), act(ActionKind::Sound, 'e')]
        );
    }
}

#[cfg(test)]
mod euler_tests {
    use super::*;

    fn stop_on_movie() -> crate::gui::sound::SoundRequest {
        crate::gui::sound::SoundRequest::Stop {
            event: crate::audio::ducking::ON_MOVIE.into(),
        }
    }

    /// `ActionPlayMovie::Stop` (0x007CE880): `ForScript_StopSound("audio_categories/ducking/OnMovie")` (CALL 0x005BA100 at
    /// 0x007CE8F3), once for each call, after what was asked before it.
    #[test]
    fn action_play_movie_stop_0x007ce880_stops_the_on_movie_ducking() {
        let earlier = crate::gui::sound::SoundRequest::Stop { event: "a".into() };
        let mut sounds = vec![earlier.clone()];
        let mut started = std::collections::HashSet::from([(0, 0)]);
        action_play_movie_stop(&mut sounds, &mut started, (0, 0));
        assert_eq!(sounds, [earlier.clone(), stop_on_movie()]);
        action_play_movie_stop(&mut sounds, &mut started, (0, 0));
        assert_eq!(sounds, [earlier, stop_on_movie(), stop_on_movie()]);
    }

    /// `ActionPlayMovie::Stop` (0x007CE880) clears its own action's started byte (+0x44, 0x007CE909) and no other's.
    #[test]
    fn action_play_movie_stop_0x007ce880_clears_the_started_byte_of_its_action_only() {
        let mut started = std::collections::HashSet::from([(0, 0), (0, 1), (1, 0)]);
        action_play_movie_stop(&mut Vec::new(), &mut started, (0, 1));
        assert_eq!(started, std::collections::HashSet::from([(0, 0), (1, 0)]));
    }

    /// `ActionPlayMovie::Stop` (0x007CE880) never reads the started byte: on an action that never started (a seek's
    /// `ResetActions` 0x007D0B20, the teardown's `Reset` 0x007CE920) the ducking is stopped all the same, the other
    /// actions' bytes as they were.
    #[test]
    fn action_play_movie_stop_0x007ce880_acts_on_an_action_that_never_started() {
        let mut sounds = Vec::new();
        let mut started = std::collections::HashSet::from([(2, 3)]);
        action_play_movie_stop(&mut sounds, &mut started, (0, 0));
        assert_eq!(sounds, [stop_on_movie()]);
        assert_eq!(started, std::collections::HashSet::from([(2, 3)]));
    }
}
