//! A cutscene's rules, as `CutscenePlayer` and `EC::Cutscene::Actor` decide them (DAOLib dev/CUTSCENES.md): the 27 kinds of
//! action the file can hold, when an action is live, the steps' times, a curve's slope, and how a cut's tags name the party.
//! No engine in it; the app (crates/paragon/src/conversation/cutscene.rs) keeps the actors' models, the camera and the
//! systems, and should call these in place of its own copies (the wiring is in the batch report).

pub mod player;
pub mod shake;
pub mod step;

// Ledger: the exe functions ported or covered by this module, by address (the doc comments cite them where they are used).
// 0x007ccf90 Bezier::DerivativeAt
// 0x007cd0a0 CutscenePlayer::ResolveTag
// 0x007cd0f0 CutscenePlayer::Skip
// 0x007cd310 EC::Cutscene::Actor::ActionHeadtracking::WantsSubsteps
// 0x007cf2d0 EC::Cutscene::Curve::GetVertexCount
// 0x007d02c0 EC::Cutscene::Curve::GetVertexTime
// 0x007d0310 EC::Cutscene::Curve::GetVertexValue
// 0x007d0360 CutscenePlayer::FindActorJumpedToPlaceAt
// 0x007d0470 CutscenePlayer::FindActorById
// 0x007d0510 CutscenePlayer::FindActorByTag
// 0x007d05b0 CutscenePlayer::IsObjectBound
// 0x007d09c0 EC::Cutscene::Actor::HasHeadtrackingAction
// 0x007d0a50 EC::Cutscene::Actor::HasRealignContAt
// 0x007d2170 Stage::GetBounds
// 0x007d2760 EC::Cutscene::Curve::SlopeAt
// 0x007d2ca0 CutscenePlayer::GetStageBounds
// 0x007d7180 EC::Cutscene::Actor::CollectDependencies
// 0x007d7210 EC::Cutscene::Actor::ActionLinkToActor::CollectDependencies
// 0x007d7e00 CutscenePlayer::MoveHenchmanActorsToEnd
// 0x007d80a0 CutscenePlayer::MoveCrustActorsToEnd
// 0x007d81e0 EC::Cutscene::Actor::AddExtendedGad
// 0x007da0f0 CutscenePlayer::CollectStepTimes
// 0x007ddaa0 EC::Cutscene::Actor::CreateAction
// 0x007e2d70 CutscenePlayer::SortActors
// 0x00691e70 GameModeCutscene::SetLodBandEdges
// 0x007cd010 CutscenePlayer::SetBlockingLoad
// 0x007cd3c0 EC::Cutscene::Actor::ActionJumpToPlace::OnBind
// 0x007ce6b0 EC::Cutscene::Actor::ActionSpeakLine::SetPaused
// 0x007ce740 EC::Cutscene::Actor::ActionPlayMovie::Update
// 0x007cf640 EC::Cutscene::Actor::GetStageLocalPosition
// 0x007cf6f0 EC::Cutscene::Actor::GetStageLocalOrientation
// 0x007d10b0 EC::Cutscene::Actor::ActionPlayAnimation::UndoAppliedGad
// 0x007d11e0 EC::Cutscene::Actor::ActionMakeActiveCamera::Update
// 0x007d8eb0 EC::Cutscene::Actor::TraceGroundHeight
// 0x007d8610 EC::Cutscene::Actor::UpdateBetweenCategories
// 0x007da1e0 EC::Cutscene::Actor::Advance
// 0x007de060 EC::Cutscene::Actor::ActionJumpToCamera::ApplyLookAtHeight
// 0x007de220 EC::Cutscene::Actor::ActionJumpToCamera::ApplyLookAtPitch
// 0x007dcd50 EC::Cutscene::Actor::ActionSnapToWalkmesh::Update
// 0x007df120 CutscenePlayer::ApplyHenchmanActions
// 0x007ce560 EC::Cutscene::Actor::DispatchMappedCreatureAnimationSounds
// 0x007ce920 EC::Cutscene::Actor::ActionPlayMovie::Reset
// 0x007ce990 EC::Cutscene::Actor::ActionAnimateFace::SetPaused
// 0x007cfdb0 EC::Cutscene::Actor::ActionDrawWeapon::AttachSlot
// 0x007d1260 EC::Cutscene::Actor::ActionDrawWeapon::Reset
// 0x007d44d0 EC::Cutscene::Actor::ActionChangeVisibility::Reset
// 0x007d6140 EC::Cutscene::Actor::UpdateFollowerAniHack
// 0x007e0d20 CutscenePlayer::AddActor
// 0x007e26e0 CutscenePlayer::CutscenePlayer
// 0x007e2a70 CutscenePlayer::CutscenePlayer
// 0x007e36b0 EC::Cutscene::Actor::Bind
// 0x007e10a0 CutscenePlayer::Teardown
// 0x007dcf20 EC::Cutscene::Actor::ActionPlayMovie::ActionPlayMovie

use crate::math::{Quat, Vec2, Vec3};

/// An action is live this far past its interval (0x00B10B98).
pub const NEAR: f32 = 1e-4;
/// The frames a second of a file with none (`CutsceneFPS` default, 0x007E1910).
pub const DEFAULT_FPS: u32 = 30;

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

/// The time the clock shows after some seconds: the nearest of the cut's frames.
pub fn frame_time(seconds: f32, fps: f32) -> f32 {
    (seconds * fps + 0.5).floor() / fps
}

/// Whether an action is live at a time, as `Actor::Advance` (0x007DA1E0) tests it before its update: its start no later
/// than the time plus the double [`SEEK_NEAR`] (`FADD double ptr [0x00B10B98]` at 0x007DA388, `FCOMPP`, the C0 test at
/// 0x007DA392) and its stop no earlier than the time less it (`FSUB` at 0x007DA3C8, `TEST AH, 0x41` at 0x007DA3D2: equal
/// counts). The sums are the x87's, of a float and a double, not the float's: a time a hair past the edge in float
/// arithmetic is out. A NaN anywhere is not live (both compares unordered).
pub fn live(start: f32, stop: f32, t: f32) -> bool {
    let t = f64::from(t);
    f64::from(start) <= t + SEEK_NEAR && t - SEEK_NEAR <= f64::from(stop)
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

/// Whether a spoken line asks for a voice at all (`ActionSpeakLine::ActionSpeakLine` 0x007DC0D0): not with its NoVOIngame
/// byte set (field 5565, the JNZ at 0x007DC2E3 past the event), not without a Text field (`text` none, JZ at 0x007DC312:
/// no event name built, so no instance at 0x007DC33D), and not without a bank, whose name `<bank>/VO/<strref>` no event
/// of the game resolves (`Resolve` false at 0x007DC383). The event the host then looks for is
/// [`crate::conversation::playing::build_voice_over_name`]'s.
pub fn action_speak_line_voice(text: u32, bank: &str, no_vo_in_game: bool) -> bool {
    !no_vo_in_game && text != u32::MAX && !bank.is_empty()
}

/// Whether `ActionSpeakLine::Update` (0x007CF840) starts its line's voice at one run, `local` seconds into the action and `dt`
/// since the actor's last run: only when `local < 0.001` (the double at 0x00B23130), `local - dt <= 0` (against the float zero at
/// 0x00ADE210) and the cut is not seeking (the player's +0x118, tested at 0x007CF877..0x007CF8B1). A line first run later, or run
/// while seeking, never sounds: the rest of the update only goes on with what is already begun. Once begun it is not begun again
/// (the action's +0x48, tested at 0x007CF8B7 and set at 0x007CF8C5).
pub fn speak_line_starts(local: f32, dt: f32, seeking: bool) -> bool {
    f64::from(local) < 0.001 && local - dt <= 0.0 && !seeking
}

/// `EC::Cutscene::Actor::ActionSpeakLine::Update` (0x007CF840): the subtitle a line's first run ([`speak_line_starts`]) hands
/// the cutscene's GUI (`GameModeCutscene::SetSubtitle` 0x00691FF0, CALL at 0x007CFA94), the line's string reference; a line
/// with none hands the empty text, which shows nothing in place of the line before. Only that run sets it: a line run later,
/// or one whose start a seek passed over, leaves the subtitle as it was. Set anew, the text is shown even where the same
/// line's was cleared before (`ClearSubtitle` 0x006920B0 only empties the GUI's text): the host forgets that clearing.
///
/// Left to the host or out: a line cut's first run hands the same text to the conversation's GUI instead
/// (`GameModeDialog::SetNPCLine` 0x0068CED0, CALL 0x007CFAB7, mode 4), which the conversation's own view of its line
/// already shows (`ConversationView::line`); the log at 0x007CFABC is behind `Stub::ReturnFalse`; the face's seek at
/// 0x007CFB59 needs the player's state 5 while seeking, where the step leaves a spoken line out ([`skips_when_seeking`]);
/// with no movie capture (`IsCapturingMovie` 0x0068CD60, CALL 0x007CF96F) the face is always handed the line's event.
pub fn action_speak_line_update(text: u32) -> Option<u32> {
    (text != u32::MAX).then_some(text)
}

/// Whether `ActionAnimateFace::Update` (0x007CE9A0) begins its face at one run: the same first-run window as
/// [`speak_line_starts`], tested by the same three branches (`local` against the double at 0x00B23130 at 0x007CE9B3, `local - dt`
/// against zero at 0x007CE9C8, the player's seeking byte +0x118 at 0x007CE9DA). A run outside it takes the seek path, which acts
/// only in the player's state 5 (0x007CEA56), the scrub the player never enters here: so a face first run late, or while
/// seeking, never plays and is never moved.
pub fn animate_face_starts(local: f32, dt: f32, seeking: bool) -> bool {
    speak_line_starts(local, dt, seeking)
}

/// Whether an actor's recorded clip is live at a time: from its start up to, not including, its end. The actor drops each clip
/// with `time < start || end <= time` (`RemoveAnimationsNotCovering` 0x007D6080).
pub fn covers(start: f32, stop: f32, t: f32) -> bool {
    start <= t && t < stop
}

/// The substep (1/30 s) the step-time gatherer adds in: the double at 0x00B231B8 holds the float 1/30, 0.033333335.
const SUBSTEP: f64 = 0.033_333_335_f32 as f64;
/// The substep grid's scale (the double 30.0 at 0x00AF7068) and the rounding half (0.5 at 0x00AE70F8) `Actor::CollectStepTimes`
/// (0x007D8B00) starts it from: `ftol(prev * 30 + 0.5) / 30` (0x007D8D9A..0x007D8DBC).
const SUBSTEP_RATE: f64 = 30.0;
const SUBSTEP_ROUND: f64 = 0.5; // 0x00AE70F8

/// `ActionHeadtracking::WantsSubsteps` (0x007CD310): false only where the player's byte +0x118 is set and +0x11E is clear
/// (`CMP` at 0x007CD319, the +0x11E test's `CMP` at 0x007CD322, its `JNZ` at 0x007CD329); the other actions' base answer (0x005C5E80) is false. Both bytes are written by the
/// player's constructors alone (0x007E2844, 0x007E285E; DAOLib dev/CUTSCENES.md), so a head tracking always wants them.
pub fn wants_substeps(player_118: bool, player_11e: bool) -> bool {
    !(player_118 && !player_11e)
}

/// The times `Actor::CollectStepTimes` (0x007D8B00, 0x007D8D9A..0x007D8E8A) adds for one action that wants substeps while the
/// player is seeking (state 5): from `prev` rounded to the 1/30 s grid (stepped up while still below `prev`), each time below
/// `time`, each added to the step's times where not there already (the caller's test). A cut's first step, whose window is its time
/// alone ([`step_window_start`]), has none: no grid time on or after `prev` is below `time`. `prev` is always a number in play
/// (`t - dt`); one that is not gives none here, where the exe's loop would not end.
pub fn seek_substeps(prev: f32, time: f32) -> Vec<f32> {
    let mut out = Vec::new();
    if !prev.is_finite() {
        return out;
    }
    let mut t = ((f64::from(prev) * SUBSTEP_RATE + SUBSTEP_ROUND).trunc() / SUBSTEP_RATE) as f32;
    while t < prev {
        t = (f64::from(t) + SUBSTEP) as f32;
    }
    while t < time {
        out.push(t);
        t = (f64::from(t) + SUBSTEP) as f32;
    }
    out
}

/// The follower pose's end `Actor::CollectStepTimes` (0x007D8B00, 0x007D8CED..0x007D8D0B) adds as a step time: its start (+0x4D8,
/// [`PoseTimer::start`]) plus its length (+0x4D0, the transition clip's, [`PoseTimer::length`]), for an actor that has a pose
/// (+0x450) and a length above 0.
pub fn follower_pose_end(has_pose: bool, length: f32, start: f32) -> Option<f32> {
    (has_pose && 0.0 < length).then_some(start + length)
}

/// The times a step advances through (`CutscenePlayer::CollectStepTimes` 0x007DA0F0 over `Actor::CollectStepTimes` 0x007D8B00):
/// each action's start and stop that lies in [`before`, `t`], once each in the order met, then the `extra` times (an actor's
/// follower pose's end, `+0x4D8 + +0x4D0` (the pose's start, read from the file by the constructor 0x007DFC60, and its clip's length, which
/// `UpdateFollowerAniHack` 0x007D6140 sets) while it has a pose (+0x450) and a positive length: 0x007D8CED; [`follower_pose_end`]), the whole sorted
/// ascending, and `t` itself added when there is none or the last is more than 1e-4 ([`SEEK_NEAR`], a double, the sum not
/// rounded to a float) below it. `before` is the window's start ([`step_window_start`]). `intervals` are the actions'
/// (start, stop). `substeps` are the 1/30 s times a seeking step's head-tracking actions add ([`seek_substeps`]), kept as they come, not
/// limited to the window or sorted before the sort here (0x007D8DF0..0x007D8E8A push them without the window's test).
pub fn step_times(
    intervals: impl IntoIterator<Item = (f32, f32)>,
    extra: impl IntoIterator<Item = f32>,
    substeps: &[f32],
    before: f32,
    t: f32,
) -> Vec<f32> {
    let mut times: Vec<f32> = Vec::new();
    // `Actor::CollectStepTimes` (0x007D8B00) takes a time at the step before too: `prev <= x` (FCOMPP of prev against x,
    // `TEST AH, 0x41` / `JP` at 0x007D8B5C, 0x007D8C48 and 0x007D8D20 let equality through), then `x <= time` (`TEST AH, 0x1`
    // at 0x007D8B96, 0x007D8C80 and 0x007D8D2C); a NaN passes neither.
    let mut add = |x: f32| {
        if before <= x && x <= t && !times.contains(&x) {
            times.push(x);
        }
    };
    for (start, stop) in intervals {
        add(start);
        add(stop);
    }
    extra.into_iter().for_each(&mut add);
    for &x in substeps {
        if !times.contains(&x) {
            times.push(x);
        }
    }
    times.sort_by(f32::total_cmp);
    // `FADD double [0x00B10B98]` at 0x007DA1B7, the sum compared unrounded with `t` (`FCOMPP`, `TEST AH, 0x41` at 0x007DA1C6).
    if times
        .last()
        .is_none_or(|&last| f64::from(last) + SEEK_NEAR < f64::from(t))
    {
        times.push(t);
    }
    times
}

/// Where a step's window starts (`CutscenePlayer::CollectStepTimes` 0x007DA0F0, 0x007DA145..0x007DA154): the time less the
/// step's seconds (`Step`'s `dt`, the clock's [`ClockStep::dt`]), rounded to a float, which each actor's `CollectStepTimes`
/// (0x007D8B00) is given as the time before ([`step_times`]' `before`). A cut's first step is by none (the clock's warm-up,
/// [`Clock::update`]), so its window is its time alone.
pub fn step_window_start(t: f32, dt: f32) -> f32 {
    t - dt
}

/// `CutscenePlayer::FindActorById` (0x007D0470): the first actor whose id is `id`.
pub fn find_actor_by_id(ids: &[i32], id: i32) -> Option<usize> {
    ids.iter().position(|&a| a == id)
}

/// `CutscenePlayer::FindActorByTag` (0x007D0510): the first actor whose tag is `tag` (exact).
pub fn find_actor_by_tag(tags: &[&str], tag: &str) -> Option<usize> {
    tags.iter().position(|&a| a == tag)
}

/// `CutscenePlayer::FindActorJumpedToPlaceAt` (0x007D0360): of the actors' JumpToPlace (25) actions with this tag that began by
/// `time` (start <= time), the actor whose action ends the latest (its stop at or past the best so far, from 0, so a later actor
/// wins a tie). `jumps[a]` are actor `a`'s (tag, start, stop).
pub fn find_actor_jumped_to_place_at(jumps: &[Vec<(&str, f32, f32)>], tag: &str, time: f32) -> Option<usize> {
    let (mut best, mut found) = (0.0f32, None);
    for (a, actor) in jumps.iter().enumerate() {
        for &(t, start, stop) in actor {
            if t == tag && start <= time && best <= stop {
                best = stop;
                found = Some(a);
            }
        }
    }
    found
}

/// `CutscenePlayer::IsObjectBound` (0x007D05B0): whether a bind record (0x4C bytes, the object's id first) holds the object.
pub fn is_object_bound(records: &[i32], object: i32) -> bool {
    records.contains(&object)
}

/// `CutscenePlayer::MoveHenchmanActorsToEnd` (0x007D7E00): the actors whose tag starts `HENCHMAN ` go to the end of the list in
/// their order, and those moved are then put in ascending order of the tenth character of the tag (the number; 0 for a tag no
/// longer than nine characters), a smaller one swapped to the front of the rest as the exe's double loop does.
pub fn move_henchman_actors_to_end(tags: &[String]) -> Vec<usize> {
    let key = |i: usize| tags[i].encode_utf16().nth(9).unwrap_or(0);
    let (mut order, mut henchmen): (Vec<usize>, Vec<usize>) = (Vec::new(), Vec::new());
    for (i, tag) in tags.iter().enumerate() {
        if tag.starts_with("HENCHMAN ") {
            henchmen.push(i);
        } else {
            order.push(i);
        }
    }
    for i in 0..henchmen.len() {
        for j in i + 1..henchmen.len() {
            if key(henchmen[j]) < key(henchmen[i]) {
                henchmen.swap(i, j);
            }
        }
    }
    order.extend(henchmen);
    order
}

/// `CutscenePlayer::MoveCrustActorsToEnd` (0x007D80A0): the actors with a crust parent (+0x508 not -1) go to the end of the list
/// in their order.
pub fn move_crust_actors_to_end(has_crust: &[bool]) -> Vec<usize> {
    let (mut order, crust): (Vec<usize>, Vec<usize>) = (0..has_crust.len()).partition(|&i| !has_crust[i]);
    order.extend(crust);
    order
}

/// `CutscenePlayer::SortActors` (0x007E2D70): the actors in an order where each follows the actors it depends on
/// (`Actor::CollectDependencies` 0x007D7180: a LinkToActor's target; `deps[a]` are the indices actor `a` waits for), each
/// round taking the first actor with none left and removing it from the rest's lists; then the first actor with the flag at
/// +0x24 is moved to the front. The exe walks a map keyed by the actors' addresses, so the order of independent actors is
/// INFERRED as the list's (0x007E2DFD: the map's key is the actor's address, a runtime value); a cycle takes the first remaining
/// entry in that order (0x007E2ECB).
pub fn sort_actors(deps: &[Vec<usize>], first_flag: &[bool]) -> Vec<usize> {
    let mut left: Vec<usize> = (0..deps.len()).collect();
    let mut waiting: Vec<Vec<usize>> = deps.to_vec();
    let mut order = Vec::with_capacity(deps.len());
    while !left.is_empty() {
        let at = left.iter().position(|&a| waiting[a].is_empty()).unwrap_or(0);
        let a = left.remove(at);
        order.push(a);
        for w in &mut waiting {
            w.retain(|&d| d != a);
        }
    }
    if let Some(at) = order.iter().position(|&a| first_flag[a]) {
        let a = order.remove(at);
        order.insert(0, a);
    }
    order
}

/// What each actor waits for in [`sort_actors`] (`Actor::CollectDependencies` 0x007D7180): the actor its camera aims at
/// (`CameraTarget`, field 5209 read into +0x80 at 0x007E01FD, where it is not -1), then the target of each of its LinkToActor
/// actions (`ActionLinkToActor::CollectDependencies` 0x007D7210, the one action that adds any), each found by id
/// (`FindActorById` 0x007D0470, the first of that id); an id no actor has adds nothing. `ids[a]` is actor `a`'s id,
/// `camera_targets[a]` its camera target and `links[a]` its LinkToActor actions' targets, in its actions' order.
pub fn actor_dependencies(ids: &[i32], camera_targets: &[Option<i32>], links: &[Vec<i32>]) -> Vec<Vec<usize>> {
    (0..ids.len())
        .map(|a| {
            camera_targets[a]
                .iter()
                .chain(&links[a])
                .filter_map(|&id| find_actor_by_id(ids, id))
                .collect()
        })
        .collect()
}

/// The order a cut's actors are bound in, as the player's list (+0x1CC) stands when its state 1 binds them (`CutscenePlayer::
/// Update` 0x007E3D30, state 0 at 0x007E3DD8 and 0x007E3DDF): [`move_henchmen_to_end`], then [`move_crust_to_end`] over what
/// that left. `tags[a]` is actor `a`'s mapping tag and `has_crust[a]` whether it has a crust parent; each answer is a list of
/// the actors' indices.
pub fn bind_order(tags: &[String], has_crust: &[bool]) -> Vec<usize> {
    let moved = move_henchman_actors_to_end(tags);
    let crust: Vec<bool> = moved.iter().map(|&a| has_crust[a]).collect();
    move_crust_actors_to_end(&crust).into_iter().map(|i| moved[i]).collect()
}

/// The order a cut's actors are stepped in: [`sort_actors`] over the bind order, once the binds are done and nothing is pending
/// (state 1, 0x007E3F45), before any step. Every step advances the actors in this order (`CutscenePlayer::Step` 0x007DD4C0
/// walks +0x1CC), so where two set the same thing at one time (the active camera, the subtitle, the fog) the later one's
/// stands, and a linked actor reads its target's place after the target has moved. `deps[a]` and `master[a]` are actor
/// `a`'s ([`actor_dependencies`]; `Master`, field 5223 read into +0x24 at 0x007DFFE1).
pub fn step_order(bind: &[usize], deps: &[Vec<usize>], master: &[bool]) -> Vec<usize> {
    let position = |a: usize| bind.iter().position(|&b| b == a);
    let waits: Vec<Vec<usize>> = bind
        .iter()
        .map(|&a| deps[a].iter().filter_map(|&d| position(d)).collect())
        .collect();
    let first: Vec<bool> = bind.iter().map(|&a| master[a]).collect();
    sort_actors(&waits, &first).into_iter().map(|i| bind[i]).collect()
}

/// A cut player's clock (`CutscenePlayer::Update` 0x007E3D30, state 3 while the area's chunk queue is empty): the seconds
/// accumulated (+0x10), the time shown on the cut's frames (+0xC), whether it has reached its last frame (+0x18), the warm-up
/// count (+0x114), the frames a second (+0x4), the last frame (+0x14) and the seek target (+0x1B0, 0 for none).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clock {
    pub acc: f32,
    pub t: f32,
    pub ended: bool,
    warm_up: u32,
    pub fps: f32,
    last_frame: i32,
    seek_target: f32,
}

/// What one update of the clock answers: the seconds `Step` goes through, its `playAll` flag (0x007E43F8: `local_64`), and
/// whether the update ran a seek (every actor's `ResetActions` and the voice state +0xE8 cleared, 0x007E4306 not taken).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClockStep {
    pub dt: f32,
    pub play_all: bool,
    pub reset: bool,
}

impl Clock {
    /// The clock of a cut loaded (`CutscenePlayer::Load` 0x007E1910): the last frame is the frames a second times the run time,
    /// truncated (`_ftol2_sse` at 0x007E1B27, stored at 0x007E1B38).
    pub fn new(fps: f32, run_time: f32) -> Self {
        Clock {
            acc: 0.0,
            t: 0.0,
            ended: false,
            warm_up: 0,
            fps,
            last_frame: (f64::from(fps) * f64::from(run_time)) as i32,
            seek_target: 0.0,
        }
    }

    /// One update (state 3, 0x007E42BB): the first steps by none with `playAll` false (0x007E43CC: the count to 1), the second
    /// by none and takes the seconds so far (0x007E42D9: the count to 2), and every later one adds the frame's seconds
    /// (0x007E42EB). From the second on, a seek target above the seconds (0x007E4306 not taken) makes them the target, resets
    /// the actors and steps with `playAll` false; the target is then cleared (0x007E4377). The frame shown is the nearest to the
    /// seconds (`_ftol2_sse` of `acc * fps + 0.5`, 0x007E438C, the half at 0x00AE70F8); until the clock has ended a frame at or
    /// past the last is the last, and the clock ends there (0x007E439F, 0x007E43A6). Once it has ended nothing clamps it: a cut
    /// held at its end (+0x110, a line's cut) runs on past its last frame. The step's seconds are the time shown less the time
    /// before (0x007E43C1).
    pub fn update(&mut self, dt: f32) -> ClockStep {
        let dt = match self.warm_up {
            0 => {
                self.warm_up = 1;
                return ClockStep {
                    dt: 0.0,
                    play_all: false,
                    reset: false,
                };
            }
            1 => {
                // `mov [esi+0x114], 2` in `CutscenePlayer::Update` 0x007E3D30.
                self.warm_up = 2;
                0.0
            }
            _ => dt,
        };
        self.acc += dt;
        let mut play_all = true;
        let mut reset = false;
        // `fcompp` of the seconds against +0x1B0 at 0x007E42FF, `jnz` at 0x007E4306.
        if self.acc < self.seek_target {
            self.acc = self.seek_target;
            play_all = false;
            reset = true;
        }
        self.seek_target = 0.0;
        // `fadd qword [0x00AE70F8]` (0.5) at 0x007E438C, then `_ftol2_sse`.
        let mut frame = (f64::from(self.acc) * f64::from(self.fps) + 0.5) as i32;
        if !self.ended && frame >= self.last_frame {
            frame = self.last_frame;
            self.ended = true;
        }
        let t = frame as f32 / self.fps;
        let step = t - self.t;
        self.t = t;
        ClockStep {
            dt: step,
            play_all,
            reset,
        }
    }

    /// `CutscenePlayer::SeekToNextSkipMarker` (0x007CF2E0): the first marker (the skip markers' starts, in order) the seconds
    /// have not reached (`acc < marker`, 0x007CF31A) becomes the seek target (+0x1B0, stored at 0x007CF340), and the next
    /// update goes there; false when there is none.
    pub fn seek_to_next_skip_marker(&mut self, markers: &[f32]) -> bool {
        match markers.iter().copied().find(|&m| self.acc < m) {
            Some(m) => {
                self.seek_target = m;
                true
            }
            None => false,
        }
    }
}

/// `Actor::HasHeadtrackingAction` (0x007D09C0): whether any of its actions is a head-tracking (28) one.
pub fn has_headtracking_action(kinds: &[u8]) -> bool {
    kinds.contains(&(ActionKind::Headtracking as u8))
}

/// `Actor::HasRealignContAt` (0x007D0A50): whether any head-tracking action with RealignCont (+0x31) holds the time, from
/// `start <= time + 1e-4` to `time - 1e-4 <= stop`. `tracks` are those actions' (realign, start, stop). The sums are the x87's,
/// in double with the double 1e-4 ([`SEEK_NEAR`]) and never rounded to a float (`FCOMPP` at 0x007D0AEF, the stop's at 0x007D0AFF).
pub fn has_realign_cont_at(tracks: &[(bool, f32, f32)], time: f32) -> bool {
    let time = f64::from(time);
    tracks.iter().any(|&(realign, start, stop)| {
        realign && f64::from(start) <= time + SEEK_NEAR && time - SEEK_NEAR <= f64::from(stop) // 0x007D0AEF
    })
}

/// The double 1e-4 at 0x00B10B98 a time is compared with for the cut's start (`UpdateBetweenCategories` 0x007D8687, 0x007D86D0),
/// the margin a step's own time must clear past its last other time to be added (`CutscenePlayer::CollectStepTimes` 0x007DA1B7),
/// and an action's liveness margin either side of its interval (`Actor::Advance` 0x007DA388 and 0x007DA3C8, [`live`]).
pub const SEEK_NEAR: f64 = 1e-4;

/// The angle `RealignOrientation` (0x007D0850) holds the offset to, in degrees: the float at 0x00C111DC (10.0 in the exe's image,
/// read by `FLD` at 0x007D095B and written by nothing in the exe).
pub const REALIGN_LIMIT_DEGREES: f32 = 10.0;

/// The double 0.5 at 0x00AE70F8 the limit is multiplied by (`FMUL` at 0x007D0967), a quaternion's dot being the cosine of half the
/// angle between two turns.
pub const REALIGN_HALF: f64 = 0.5;

/// The cosine `RealignOrientation` compares the offsets' dot with (0x007D095B to 0x007D0974): the limit times the degrees' double
/// at 0x00AF14C0 (0x007D0961, [`crate::math::angle::RADIANS_PER_DEGREE`]) times 0.5, `_CIcos` of it.
pub fn realign_cos_limit() -> f32 {
    let angle = (f64::from(REALIGN_LIMIT_DEGREES) * crate::math::angle::RADIANS_PER_DEGREE * REALIGN_HALF) as f32;
    f64::from(angle).cos() as f32
}

/// The look-at flags an actor keeps (`Actor` +0x15E, +0x15F, +0x160, +0x161, +0x162) for `RealignOrientation` (0x007D0850): whether the
/// model's eye offset is passed to the look-at (+0x15E), whether the test against the offset it has is skipped (+0x15F), whether the
/// offset was passed the last time (+0x160), the start of a head tracking realigning (+0x161), and whether a head tracking has
/// applied the look since the step began (+0x162). The counter +0x164 and the player byte +0x11E that gates it are not kept:
/// +0x11E is written by the player's two constructors (0x007E26E0, 0x007E2A70) as 0 and by nothing else, so the counter's branch
/// (0x007D088B, 0x007D0899) never realigns, and the counter is read only there.
/// What the crossing of category 20 knows of an actor (`UpdateBetweenCategories` 0x007D8610).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CrossingActor {
    /// It has a look-at (`GetLookAt` 0x007CF730 not null, 0x007D865E).
    pub has_look_at: bool,
    /// It has a head-tracking action (`HasHeadtrackingAction` 0x007D09C0).
    pub has_headtracking: bool,
    /// A `RealignCont` head tracking is live at the time (`HasRealignContAt` 0x007D0A50).
    pub realign_cont_at: bool,
    /// Its pose (+0x454, `CutsceneActorPose`); None for -1.
    pub pose: Option<i32>,
    /// The pose its creature stood in before the cut (+0x458, `CutsceneActorPreviousPose`); None for -1.
    pub previous_pose: Option<i32>,
}

/// What the crossing asks of the actor's look-at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Crossed {
    /// `ResetToNeutral` then `ClearEyeOffsetRotation` (0x007D8692, 0x007D86A0).
    pub reset_to_neutral: bool,
    /// `RealignOrientation` follows (0x007D871F).
    pub realign: bool,
}

/// The look-at part of `Actor::Reset` (0x007D8920, from `CutscenePlayer::Teardown` 0x007E10A0 for every actor and from `Update`'s
/// state 5 rewind, which the player never enters): an actor with a look-at (`GetLookAt` 0x007CF730, not null: `TEST` of the result at
/// 0x007D8AD9) that is no participant of the cut's conversation (`FindConversationParticipant` 0x007CD250 null, `JNZ` at 0x007D8ADD) has
/// it reset to neutral without a restart (`ResetToNeutralNoRestart` 0x006CAB40) and its clips begun again (`StartPartClips` 0x006C9EF0).
/// A participant's look-at is the conversation's (`Conversation::~Conversation` 0x007F1040 resumes it).
pub fn resets_look_at_at_cut_end(has_look_at: bool, conversation_participant: bool) -> bool {
    has_look_at && !conversation_participant
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Realign {
    pub offset: bool,
    pub skip_test: bool,
    pub passed: bool,
    pub start: bool,
    pub applied: bool,
}

impl Realign {
    /// `Actor::Advance` (0x007DA1E0) clears +0x15E, +0x15F and +0x161 first (the stores at 0x007DA24E, 0x007DA255, 0x007DA25C).
    pub fn advance(&mut self) {
        self.offset = false;
        self.skip_test = false;
        self.start = false;
    }

    /// `CutscenePlayer::Step` (0x007DD4C0) clears +0x162 of every actor before its times (the store at the head of its loop).
    pub fn step(&mut self) {
        self.applied = false;
    }

    /// The look-at part of `UpdateBetweenCategories` (0x007D8610) in the crossing of category 20, for an actor that has a look-at
    /// (`GetLookAt` null ends it, 0x007D865E). First the neutral reset: an actor with no pose (+0x454 -1, 0x007D8667) whose creature
    /// stood in one before the cut (+0x458, `CutsceneActorPreviousPose`, not -1, 0x007D8671) at a time under 1e-4 (0x007D867C) has
    /// its look-at reset to neutral and its eye offset cleared (`ResetToNeutral` CALL 0x006CAB90 at 0x007D8692, `ClearEyeOffsetRotation`
    /// CALL 0x006CA130 at 0x007D86A0) and the offset, the skip and the realign set (0x007D86A5, 0x007D86AB, 0x007D86B1). Then, for a
    /// head-tracking action (`HasHeadtrackingAction` 0x007D09C0, the call at 0x007D86B9): at a time under 1e-4 (0x007D86D0) the offset
    /// and the realign are set (the stores at 0x007D86E3, 0x007D86E9), and with the player seeking (state 5, 0x007D86F6) the test is
    /// skipped (0x007D86F8); a `RealignCont` action live at the time (`HasRealignContAt` 0x007D0A50, 0x007D8707) sets the offset
    /// (0x007D8710). Answers whether the look-at is reset and whether `RealignOrientation` follows (the call at 0x007D871F is made for
    /// any head-tracking actor with a look-at).
    pub fn crossing(&mut self, time: f32, seeking: bool, actor: CrossingActor) -> Crossed {
        let CrossingActor {
            has_look_at,
            has_headtracking,
            realign_cont_at,
            pose,
            previous_pose,
        } = actor;
        if !has_look_at {
            return Crossed::default();
        }
        let reset_to_neutral = pose.is_none() && previous_pose.is_some() && f64::from(time) < SEEK_NEAR;
        if reset_to_neutral {
            self.offset = true;
            self.skip_test = true;
            self.start = true;
        }
        if !has_headtracking {
            return Crossed {
                reset_to_neutral,
                realign: false,
            };
        }
        if f64::from(time) < SEEK_NEAR {
            self.offset = true;
            self.start = true;
            if seeking {
                self.skip_test = true;
            }
        }
        if realign_cont_at {
            self.offset = true;
        }
        Crossed {
            reset_to_neutral,
            realign: true,
        }
    }

    /// `ActionHeadtracking::Update` (0x007D0D00) on its first update with RealignStart (+0x30, the action's field 5628): the three
    /// flags set (the stores at 0x007D0D84, 0x007D0D8E and 0x007D0D98) and `RealignOrientation` at once.
    pub fn update(&mut self) {
        self.offset = true;
        self.skip_test = true;
        self.start = true;
    }

    /// `Actor::RealignOrientation` (0x007D0850) for the offset it passes to the look-at, `dot` being the absolute dot of the model's
    /// eye offset with the one the look-at holds (`Dot4` 0x004CB3B0, called at 0x007D093D, `FABS` 0x007D0942). With +0x162 set and no
    /// realign (+0x161 clear, 0x007D08BA) the offset flag is cleared first (0x007D08C0); the offset is then asked for as +0x15E says
    /// (0x007D08F7). Unless +0x15F or +0x160 is set (0x007D092A, 0x007D0933) an offset within the limit's cosine of the one held
    /// (`cos` < `dot` is false, the test at 0x007D0988, 0x007D098B) is not passed. Stores +0x160 (0x007D099E) and answers whether to
    /// pass the offset to `SetEyePlacement` (the call at 0x007D09A7).
    pub fn realign_orientation(&mut self, dot: f32) -> bool {
        if self.applied && !self.start {
            self.offset = false;
        }
        let passed = self.offset
            && (self.skip_test
                || self.passed
                || realign_cos_limit().partial_cmp(&dot.abs()) != Some(std::cmp::Ordering::Less));
        self.passed = passed;
        passed
    }
}

/// A cutscene player's state numbers (`CutscenePlayer` +0x94): 3 playing, 5 seeking fast, 6 failed to load, 7 ending.
pub const STATE_PLAYING: u32 = 3;
pub const STATE_SEEKING: u32 = 5;
pub const STATE_FAILED: u32 = 6;
pub const STATE_ENDING: u32 = 7;
/// The state `CutscenePlayer::Load` (0x007E1910) leaves a cut that loaded in (the store at 0x007E21DF).
pub const STATE_LOADED: u32 = 0;

/// Part of `CutscenePlayer::Load` (0x007E1910): the state (+0x94) a load ends in. A cut whose area-required byte (field 5019,
/// 0x139B, 1 where unwritten, read at 0x007E1A0F) is set fails where no area is current ([`STATE_FAILED`], 0x007E1A21) and
/// reads nothing more; any other loads ([`STATE_LOADED`]).
pub fn load_state(area_required: bool, area_current: bool) -> u32 {
    if area_required && !area_current {
        STATE_FAILED
    } else {
        STATE_LOADED
    }
}

/// What `CutscenePlayer::Skip` (0x007CD0F0) writes: bit 1 of the flags byte (+0x99) cleared, the state set to ending (7), and
/// the skipped flag (+0x119) set when the cut's run time (+8, `CutscenePlayer::Load` 0x007E1ABF: the last frame is the frames a
/// second times it, 0x007E1B24) is at or before the time shown (+0xC). `CutscenePlayer::Start` (0x007CD0D0) clears it
/// (0x007CD0E1); Skip never does. It is called by a script cutscene's skip with no marker left (0x00691E3F) and by
/// `CutscenePlayer::Update` once the clock has ended, for a cut not held at its end (+0x110 clear, 0x007E440B-0x007E441C).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SkipEffect {
    pub clear_flag_bit_1: bool,
    pub state: u32,
    pub set_skipped: bool,
}

pub fn skip(start: f32, now: f32) -> SkipEffect {
    SkipEffect {
        clear_flag_bit_1: true,
        state: STATE_ENDING,
        set_skipped: start <= now,
    }
}

/// `GameModeCutscene::HandleMessage_SkipCutsceneMessage` (0x00691D60): a script cutscene's skip, given to its player.
/// - The player first seeks to its next skip marker (`SeekToNextSkipMarker` 0x007CF2E0, called at 0x00691E23). If there is
///   one, that is all the skip does (the JNZ at 0x00691E2A).
/// - If no marker is left, the player's +0x1B4 byte is set (0x00691E32). This is `stop_on_release`: as the cut is let go,
///   its sounds stop instead of playing out, and its faces' fades are cancelled. Then the player is skipped to its end
///   (`CutscenePlayer::Skip` 0x007CD0F0, called at 0x00691E3F, which sets the ending state 7: the clock is ended).
///
/// Returns true when it sought a marker.
pub fn handle_message_skip_cutscene_message(clock: &mut Clock, markers: &[f32], stop_on_release: &mut bool) -> bool {
    if clock.seek_to_next_skip_marker(markers) {
        return true;
    }
    *stop_on_release = true;
    clock.ended = true;
    false
}

/// How an animation action the follower animation hack strips is decided (`ApplyFollowerAniHack` 0x007E33C0): the actor has
/// a pose (+0x450), `CutsceneActorPoseHumanoid` (+0x451) and an appearance (+0x3E0) whose `PlayHumanoidAnimations` is clear.
pub fn strips_with_no_entry(has_pose: bool, pose_humanoid: bool, plays_humanoid: Option<bool>) -> bool {
    has_pose && pose_humanoid && plays_humanoid == Some(false)
}

/// The pose loop a stripped follower with no table 289 entry plays: the literal `L"pause"` at 0x00B23674, which
/// `ApplyFollowerAniHack` (0x007E3621) assigns to the loop's name (+0x478).
pub const FOLLOWER_ANI_HACK_DEFAULT_IDLE: &str = "pause";

/// What `ApplyFollowerAniHack` does to an actor it strips: which of its actions it takes off the list, and the loop it plays.
#[derive(Clone, Debug, PartialEq)]
pub struct FollowerAniHack {
    /// For each action in the list's order, whether it is taken off (`RemoveAt` 0x004A62E0 at 0x007E35E6).
    pub removed: Vec<bool>,
    /// The pose loop's name (+0x478, 0x007E3641): the entry's `IdleAnimation`, else [`FOLLOWER_ANI_HACK_DEFAULT_IDLE`].
    pub idle: String,
}

/// `EC::Cutscene::Actor::ApplyFollowerAniHack` (0x007E33C0), at the end of `Actor::Bind`: an actor whose creature has an entry
/// in table 289 (`entry`, `FindFollowerAniHackEntry` 0x007E2210), or that [`strips_with_no_entry`] (0x007E340E-0x007E3456),
/// is stripped; else nothing changes (None). A stripped actor loses each animation action (type 4, 0x007E34B6) its entry
/// does not keep ([`AniHack::keeps`], 0x007E34F3-0x007E35A3), every one where it has no entry, and plays the entry's idle,
/// or `pause` with none (0x007E361D-0x007E3647); its pose timer is [`PoseTimer::strip`]ped. `animation_clips` gives each
/// action in the list's order: its clip file for an animation action, None for any other.
pub fn apply_follower_ani_hack(
    entry: Option<&AniHack>,
    has_pose: bool,
    pose_humanoid: bool,
    plays_humanoid: Option<bool>,
    animation_clips: impl IntoIterator<Item = Option<String>>,
) -> Option<FollowerAniHack> {
    if entry.is_none() && !strips_with_no_entry(has_pose, pose_humanoid, plays_humanoid) {
        return None;
    }
    let removed = animation_clips
        .into_iter()
        .map(|clip| clip.is_some_and(|c| !entry.is_some_and(|e| e.keeps(&c))))
        .collect();
    let idle = entry
        .map_or(FOLLOWER_ANI_HACK_DEFAULT_IDLE, |e| e.idle.as_str())
        .to_owned();
    Some(FollowerAniHack { removed, idle })
}

/// A vertex of a curve (`EC::Cutscene::Curve`, `GetVertexTime`/`GetVertexValue` 0x007D02C0/0x007D0310): its time and value,
/// the transition to the next (0 bezier, 1 linear, 2 step) and the bezier's two controls as (time, value).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vertex {
    pub time: f32,
    pub value: f32,
    pub transition: u8,
    pub control1: [f32; 2],
    pub control2: [f32; 2],
}

/// A segment no longer than this has no slope (`Curve::SlopeAt`, the float at 0x00B23128 compared at 0x007D2851).
pub const SLOPE_MIN_SPAN: f32 = 1e-6;
/// `Bezier::SolveParameter` (0x007CCDF0) stops once its time curve is this near the time (the float at 0x00B23124, 0x007CCEA8).
pub const SOLVE_PARAMETER_TOLERANCE: f32 = 1e-5;
/// `Bezier::SolveParameter` (0x007CCDF0) halves its interval at most this many times (`CMP DL, 0x14` at 0x007CCED0).
pub const SOLVE_PARAMETER_STEPS: u32 = 20;

/// A curve's slope at a time (`Curve::SlopeAt` 0x007D2760): 0 under two vertices; the time put at the first vertex's where
/// it is not past it, else at the last's where it is not before it (0x007D2783 to 0x007D27EA); the segment that of the
/// first vertex after the first whose time is not before it, the first segment where none is (0x007D27F3 to 0x007D282B);
/// 0 where the segment is no longer than `SLOPE_MIN_SPAN` or its transition (field 0x1504) is a step (2) or unknown.
/// Linear (1): the rise over the span. Bezier (0): dV/ds of the segment's value curve at the s where its time curve
/// reaches the time (`Bezier::DerivativeAt` 0x007CCF90, bisection 0x007CCDF0), divided by the span, not by dT/ds (so true
/// only for evenly spaced controls).
pub fn slope_at(v: &[Vertex], time: f32) -> f32 {
    if v.len() < 2 {
        return 0.0;
    }
    let (first, last) = (v[0].time, v[v.len() - 1].time);
    let t = if first >= time {
        first
    } else if last <= time {
        last
    } else {
        time
    };
    let k = (1..v.len()).find(|&k| t <= v[k].time).map_or(0, |k| k - 1);
    let (a, b) = (&v[k], &v[k + 1]);
    let span = b.time - a.time;
    if span <= SLOPE_MIN_SPAN {
        return 0.0;
    }
    match a.transition {
        1 => (b.value - a.value) / span,
        0 => {
            let x = |s: f32| {
                let u = 1.0 - s;
                u * u * u * a.time
                    + 3.0 * u * u * s * a.control1[0]
                    + 3.0 * u * s * s * a.control2[0]
                    + s * s * s * b.time
            };
            // 0x007CCDF0: bisection on [0, 1] until |x(s) - t| is within the tolerance; the upper end moves only where x(s)
            // is past the time (0x007CCEB5 to 0x007CCEC4), the lower one otherwise.
            let (mut lo, mut hi) = (0.0f32, 1.0f32);
            let mut s = 0.5;
            for _ in 0..SOLVE_PARAMETER_STEPS {
                s = (hi - lo) * 0.5 + lo;
                let off = x(s) - t;
                if off.abs() <= SOLVE_PARAMETER_TOLERANCE {
                    break;
                }
                if off > 0.0 {
                    hi = s;
                } else {
                    lo = s;
                }
            }
            let dv = a.value * (-3.0 + 6.0 * s - 3.0 * s * s)
                + a.control1[1] * (3.0 - 12.0 * s + 9.0 * s * s)
                + a.control2[1] * (6.0 * s - 9.0 * s * s)
                + b.value * 3.0 * s * s;
            dv / span
        }
        _ => 0.0,
    }
}

/// The heading a velocity gives (`Vector::ToAngle` 0x004EE570: degrees, 0 along +y, counter-clockwise), which
/// `ActionOrientationFollowsCurve` (0x007CFD60) turns its actor to.
pub fn heading_degrees(velocity: Vec2) -> f32 {
    velocity.extend(0.0).to_angle()
}

/// `ForScript_StringToInt`: `_wcstol(str, &end, 0)` (0x004C0975), the one parse of the script world (`vm::strings::wcstol`): the C
/// blanks alone skipped, a sign, the base from the prefix, as far as the digits go, 0 for none, the type's end on overflow.
pub use crate::scripting::strings::wcstol as string_to_int;

/// The seconds the conversation's camera offset fades over at the start of a line's cut (`UpdateBetweenCategories`
/// 0x007D8816..0x007D8904: `1 - t / 3` while `t <= 3`).
pub const OFFSET_FADE: f32 = 3.0;

/// The conversation camera's incoming offset still left at the cut's time `t` (category 50's crossing, once per step): the
/// offset the cut began with faded by `1 - t / 3` while `t <= 3`, zero past it.
pub fn faded_offset(incoming: Vec3, t: f32) -> Vec3 {
    if t <= OFFSET_FADE {
        let k = 1.0 - t / OFFSET_FADE;
        Vec3::new(incoming.x * k, incoming.y * k, incoming.z * k)
    } else {
        Vec3::ZERO
    }
}

/// A turn of a yaw about z, a pitch about x and a roll about y, in degrees, in that order (`FromYawPitchRoll` 0x004EE200).
pub fn euler(yaw: f32, pitch: f32, roll: f32) -> Quat {
    Quat::from_yaw_pitch_roll(yaw, pitch, roll)
}

/// A clip's travel kept on an actor's extended list at its end (`AddExtendedGadAtEnd` 0x007D9450), applied each step after the
/// live clips: its stage-local `position`, its `orientation`, a blend `weight` (none for a direct entry, a negative word in
/// the exe) and whether it sets ApplyFutureGads (+0x20).
#[derive(Clone, Copy, Debug)]
pub struct Extended {
    pub position: Vec3,
    pub orientation: Quat,
    pub weight: Option<f32>,
    pub future: bool,
}

/// `GetExtendedGadOrientation` (0x007D3A90): the product of the extended entries that are direct (a negative word) and set
/// ApplyFutureGads (+0x20, 0x007D3B65), each new one on the left: `entry x product` (0x007D3B80). An entry that does not set it
/// still turns the actor itself (`ApplyExtendedGads`), but not the clips after it.
pub fn get_extended_gad_orientation(extended: &[Extended]) -> Quat {
    extended
        .iter()
        .filter(|e| e.weight.is_none() && e.future)
        .fold(Quat::IDENTITY, |product, e| e.orientation * product)
}

/// An actor's place and turn while its clips are applied.
#[derive(Clone, Copy, Debug)]
pub struct Placed {
    pub position: Vec3,
    pub orientation: Quat,
}

/// The crossing of category 20 (`UpdateBetweenCategories` 0x007D8610 -> `ApplyExtendedGads` 0x007D84A0 at 0x007D8642, then
/// `ApplyBlendGads` 0x007D8240 at 0x007D8649). Each extended entry in the order they were made: a stored weight of 0 or more
/// goes on the blend list (0x007D8557..0x007D85F4), a negative one is added directly, its position as stored (turned by the
/// stage's `stage_turn`) and its orientation multiplied onto the stage-local turn, `ext x local` (0x007D85B9), so the world
/// turn becomes `stage x ext x conj(stage) x cur`. A weight that is NaN goes on the blend list too (`FCOMP` at 0x007D8559,
/// `TEST AH, 0x41`: only a strictly negative weight is direct). Then the blend list `blend` (weight, position,
/// orientation) is resolved and cleared ([`apply_blend_gads`] 0x007D8240). The extended entries follow the live clips on the
/// list, in the order they were made (`AddExtendedGad` 0x007D81E0 pushes at the end, from `AddExtendedGadAtEnd` 0x007D9450 as an
/// action ends), which is by stop, ties by the action vector's order (`Advance` 0x007DA1E0 updates the actions in it). `placed` is none for an actor
/// not placed yet, which the blends then leave be. True when an entry moved the actor (the engine's `SetStagePlace` ran).
pub fn cross_twenty(
    placed: &mut Option<Placed>,
    stage_turn: Quat,
    extended: &[Extended],
    blend: &mut Vec<(f32, Vec3, Quat)>,
) -> bool {
    let mut moved = false;
    for e in extended {
        match e.weight {
            None => {
                moved = true;
                if let Some(p) = placed.as_mut() {
                    // GetStageLocalPosition plus the stored position (`ADDPS` at 0x007D8591), set back by SetStagePlace
                    // (CALL 0x007D859C): the world place gains the position turned by the stage.
                    p.position += stage_turn.rotate(e.position);
                    // The entry times the stage-local turn (`Multiply` CALL 0x007D85B9, the entry first), set back by
                    // SetStageLocalOrientation (CALL 0x007D85C4): the world turn becomes `stage x ext x conj(stage) x cur`.
                    let local = get_stage_local_orientation(p.orientation, stage_turn);
                    p.orientation = stage_turn * (e.orientation * local);
                }
            }
            Some(w) => blend.push((w, e.position, e.orientation)),
        }
    }
    let applied = apply_blend_gads(placed.as_mut(), stage_turn, blend);
    moved || applied
}

/// The weights' sum the blend list must pass before it applies (`FCOMP double ptr [0x00B231B0]` at 0x007D8316, a double
/// 1e-6 the float sum is compared against, strictly: `TEST AH, 0x41` at 0x007D831E skips on less or equal).
pub const BLEND_WEIGHT_MIN: f64 = 1e-6;

/// `EC::Cutscene::Actor::ApplyBlendGads` (0x007D8240): the actor's blend list (+0x538; weight, position, orientation each)
/// resolved and cleared. The weights are summed in order from 0 (0x007D82A3..0x007D8310, each sum kept as a float); with
/// the sum W above [`BLEND_WEIGHT_MIN`], each entry in order has `s = w / W` (0x007D83C2) and moves the actor in the stage's
/// frame: its stage-local place (`GetStageLocalPosition` CALL 0x007D842A) plus the position times `s` (0x007D83E2..0x007D843D)
/// set back by `SetStagePlace` (CALL 0x007D8448), so the world place gains the position turned by `stage_turn`, times `s`;
/// its stage-local turn (`GetStageLocalOrientation` CALL 0x007D8456) multiplied on the left by `Slerp(UnitW, quat, s)`
/// (0x007D840C..0x007D8417, `Multiply` CALL 0x007D8469) and set back by `SetStageLocalOrientation` (CALL 0x007D8474), so the
/// world turn becomes `stage x slerp x conj(stage) x cur`. The list is emptied whether or not (`_Tidy` CALL 0x007D8485).
/// Alone, an entry applies whole at any weight above the minimum; entries of weight 0 alone change nothing. `placed` is
/// none for an actor not placed yet, left be. True when an entry was applied.
pub fn apply_blend_gads(mut placed: Option<&mut Placed>, stage_turn: Quat, blend: &mut Vec<(f32, Vec3, Quat)>) -> bool {
    let list = std::mem::take(blend);
    let total = list.iter().fold(0.0f32, |sum, b| b.0 + sum);
    if f64::from(total) <= BLEND_WEIGHT_MIN {
        return false;
    }
    for (w, position, orientation) in list {
        let s = w / total;
        if let Some(p) = placed.as_deref_mut() {
            p.position += stage_turn.rotate(position * s);
            let local = get_stage_local_orientation(p.orientation, stage_turn);
            p.orientation = stage_turn * (Quat::IDENTITY.slerp(orientation, s) * local);
        }
    }
    true
}

/// The dialogue mode's box in xy that walkers are kept out of (`GameModeDialog` +0x2D0..+0x2E4, tested by `IsPointInBounds`
/// 0x0068CCF0; a line with no cut writes it as the speaker's and the camera partner's box, a line with a cut as the cutscene's
/// stage bounds: [`KeepOut::around`], [`KeepOut::from_stage`]), and the creatures it has held (`AddKeptCreature` 0x0068F820, the mode's vector at +0x2F0).
///
/// The kept walkers are a set, never cleared, as the mode is: `GameModeDialog` is made once (`GameModeController::Initialize`
/// 0x00641A1B, the one caller of its constructor 0x00690E70) and its vector is touched only by `AddKeptCreature` and the destructor, so
/// every leave answers every walker ever kept, in this session. That is observable: the leave writes 0 into the timer of the walker's
/// movement record whatever has made it wait since, so a walker kept in an early conversation and blocked by something else later has
/// that wait cut short by a later conversation's end. What is not observable is the vector's duplicates (a walker held again after
/// its state left 4) and its order (each walker's write is its own), so a set keeps one of each, in id order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeepOut {
    pub min: Vec2,
    pub max: Vec2,
    pub kept: std::collections::BTreeSet<u32>,
}

/// What the walker's movement record is set to when it is held: state 4 with a timer of `i32::MAX` (0x7FFFFFFF).
pub const KEPT_STATE: i32 = 4;
pub const KEPT_TIMER: i32 = i32::MAX;

impl KeepOut {
    /// The box a line with no cut sets (`GameModeDialog::ShowLine` 0x0068E250, 0x0068EA0A-0x0068EA77 (not 0x0068E3A0-0x0068E43A, the speaker's name and the old cut's teardown, nor 0x0068E4A5, a string's text): MINPS, MAXPS, then 1.0 off each minimum and on each maximum): the speaker's place and
    /// the camera partner's, the least and the most of each axis, widened by 1.0 in x and y (z is stored but never tested).
    pub fn around(&mut self, speaker: Vec3, partner: Vec3) {
        self.min = Vec2::new(speaker.x.min(partner.x) - 1.0, speaker.y.min(partner.y) - 1.0);
        self.max = Vec2::new(speaker.x.max(partner.x) + 1.0, speaker.y.max(partner.y) + 1.0);
    }

    /// A line's cut sets it from the stage (`CutscenePlayer::GetStageBounds` 0x007D2CA0, written straight into +0x2D0 and +0x2E0
    /// at 0x0068E5A5, the call at 0x0068E5B9): [`stage_bounds`]' answer; where the stage has none (it answers false), the box stands as it was.
    pub fn from_stage(&mut self, bounds: Option<(Vec3, Vec3)>) {
        if let Some((min, max)) = bounds {
            self.min = Vec2::new(min.x, min.y);
            self.max = Vec2::new(max.x, max.y);
        }
    }

    /// The dialogue mode's leave (`GameModeDialog::Leave` 0x006910D0, after the conversation is deleted): the box is zeroed
    /// (+0x2D0..+0x2EC, so nothing is inside it) and the walkers it held are answered, to have their wait's timer set to 0
    /// ([`crate::ai::in_way::Blocked::release`]; the leave's loop over +0x2F4 does this to each one that still exists). The vector is
    /// the mode's own, and only its constructors, `AddKeptCreature` (0x0068F820) and the destructor's tidy touch it (every
    /// `GameModeDialog` function read for +0x2F0): every leave answers every walker ever kept, and a wait begun since for another
    /// reason has its timer set to 0 too (see [`KeepOut`] for why the set is kept whole).
    pub fn leave(&mut self) -> Vec<u32> {
        self.min = Vec2::ZERO;
        self.max = Vec2::ZERO;
        self.kept.iter().copied().collect()
    }

    /// `IsPointInBounds` (0x0068CCF0): strictly inside the box in xy.
    pub fn is_point_in_bounds(&self, xy: Vec2) -> bool {
        self.min.x < xy.x && xy.x < self.max.x && self.min.y < xy.y && xy.y < self.max.y
    }

    /// `CSSubActionHandler::KeepWalkerOutOfConversation` (0x007A3B90, called at 0x007A961A on every walking update): only in
    /// game mode 4 (`dialogue`), for a creature with a movement record not already in state 4 (`movement_state`); the point
    /// `2 x personal_space` ahead of the walker along its `direction` is looked at, and a walker outside the box with that
    /// point inside it is held (state 4, timer 0x7FFFFFFF) and kept. Answers whether it was held.
    pub fn keep_walker_out_of_conversation(
        &mut self,
        dialogue: bool,
        movement_state: Option<i32>,
        id: u32,
        at: Vec2,
        direction: Vec2,
        personal_space: f32,
    ) -> bool {
        if !dialogue || movement_state.is_none_or(|s| s == KEPT_STATE) {
            return false;
        }
        let reach = personal_space + personal_space;
        let ahead = at + direction * reach;
        if self.is_point_in_bounds(at) || !self.is_point_in_bounds(ahead) {
            return false;
        }
        self.kept.insert(id);
        true
    }
}

/// A stage's bounds (`Stage::GetBounds` 0x007D2170, `CutscenePlayer::GetStageBounds` 0x007D2CA0 for a stage file whose header
/// reads `GFF V4.0`): the minimum and maximum of every place's and camera's position turned by the stage's orientation and
/// moved by its position, widened by 1.0 on each axis; none for a stage with no place or camera. The initial box is
/// +-65505.
pub fn stage_bounds(
    points: &[Vec3],
    stage_position: Vec3,
    stage_orientation: crate::math::Quat,
) -> Option<(Vec3, Vec3)> {
    if points.is_empty() {
        return None;
    }
    let (mut min, mut max) = ([65505.0f32; 3], [-65505.0f32; 3]);
    for p in points {
        let moved = (stage_orientation.rotate(*p) + stage_position).to_array();
        for i in 0..3 {
            min[i] = min[i].min(moved[i]);
            max[i] = max[i].max(moved[i]);
        }
    }
    Some((
        Vec3::from_array(min.map(|v| v - 1.0)),
        Vec3::from_array(max.map(|v| v + 1.0)),
    ))
}

/// The distances of a cutscene's level-of-detail bands in metres (`GameModeCutscene::SetLodBandEdges` 0x00691E70: 19 and 39,
/// DAOLib PARTY.md); the explore mode's are 10 and 29. The renderer's LOD choice is the host's.
pub const LOD_EDGES: [f32; 2] = [19.0, 39.0];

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

/// `Actor::TraceGroundHeight` (0x007D8EB0): a ray from `range` above the point straight down (to -100000), the highest hit that
/// does not carry the ignore flag (bit 24 of the hit's flags) gives the height; none where nothing qualifies, and the point is
/// left. `hits` are the ray's hits as (height, ignored). The two ranges the exe tries (2.0, then 100000.0: `SnapToWalkmesh`
/// 0x007DA4F0, the calls at 0x007DA503 and 0x007DA520) are the caller's.
pub fn trace_ground_height(hits: &[(f32, bool)]) -> Option<f32> {
    hits.iter().filter(|h| !h.1).map(|h| h.0).reduce(f32::max)
}

/// `ActionSnapToWalkmesh::Update` (0x007DCD50): where the actor's world position, snapped to the walkmesh, differs from where it
/// is, both its base place (+0x90) and its current stage-local place move by that difference. `snapped` is the snapped world
/// position or none where the snap failed; answers the new (base, local) places.
pub fn snap_to_walkmesh(world: Vec3, snapped: Option<Vec3>, base: Vec3, local: Vec3) -> Option<(Vec3, Vec3)> {
    let s = snapped?;
    let d = s - world;
    Some((base + d, local + d))
}

/// `Actor::GetStageLocalPosition` (0x007CF640): the world position less the stage's, turned back by the stage's orientation.
pub fn get_stage_local_position(world: Vec3, stage_position: Vec3, stage_orientation: Quat) -> Vec3 {
    stage_orientation.conjugate().rotate(world - stage_position)
}

/// `Actor::SetStagePlace` (0x007D0660): the world place of a stage-local one, the stage's place plus the local place turned
/// by the stage's orientation (`RotateVector` CALL 0x007D0683, `ADDPS` at 0x007D069D), which the caller hands on as the
/// model's place (`SetModelPlace` 0x007CF450, [`step::set_model_place`]).
pub fn set_stage_place(local: Vec3, stage_position: Vec3, stage_orientation: Quat) -> Vec3 {
    stage_position + stage_orientation.rotate(local)
}

/// `Actor::GetStageLocalOrientation` (0x007CF6F0): `conj(stage orientation) x world orientation`.
pub fn get_stage_local_orientation(world: Quat, stage_orientation: Quat) -> Quat {
    stage_orientation.conjugate() * world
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

/// `CutscenePlayer::Update` (0x007E3D30), a cut naming a movie of its own (field 5008, the player's +0x124): the movie plays
/// in place of the cut. `ending` is the player's state 7 as this branch sets it. Answers what the update answers where it
/// makes no step, none where the cut plays on.
/// - With no movie (the size +0x138 0, `JZ` at 0x007E4221) the player stays in state 3 and steps.
/// - With one, at the end of state 2 once the actors are bound (0x007E421A-0x007E427E), the state becomes 7 (0x007E4243) and
///   the name with [`MOVIE_EXTENSION`] (`operator+` with 0x00B235F8 at 0x007E424D, with no test for a '.', unlike
///   [`action_play_movie`]) goes to `ForScript_PlayMovie` (0x006DC680, CALL at 0x007E426D): queued (`QueueMovie` 0x006DC660), the
///   movie mode filed unforced ([`crate::interface::Interface::play_movie`]). That update makes no step (0x007E42A8) and
///   answers true (state 7 is above 2, 0x007E44D2 to 0x007E44F5).
/// - Every update after it, in state 7, does nothing and answers false (0x007E458F-0x007E45A7): the cutscene mode marks
///   itself finished (`GameModeCutscene::Update` 0x00692C60); the dialogue mode ignores the answer (CALL at 0x0068DF79), and
///   its `IsFinished` (0x007CD290) stays false, the clock's end (+0x18) never being set.
///
/// Left: the test of EclipseGame +0x259 (0x007E422C), which keeps the cut playing while set: only the `capturemovie`
/// command-line switch sets it (0x00404CEA, cleared by the constructor at 0x0040DF0C).
pub fn update_cut_movie(movie: &str, ending: &mut bool, interface: &mut crate::gui::Interface) -> Option<bool> {
    if *ending {
        return Some(false);
    }
    if movie.is_empty() {
        return None;
    }
    *ending = true; // MOV dword ptr [ESI + 0x94], 7 at 0x007E4243
    interface.movies.push(format!("{movie}{MOVIE_EXTENSION}")); // QueueMovie 0x006DC660, CALL at 0x006DC6BA
    interface.play_movie(); // CALL 0x006DC680 at 0x007E426D
    Some(true)
}

/// What `ActionPlayMovie::Update` (0x007CE740) does in a step: nothing while the player seeks (state 5); the first step at or
/// before `dt` into the action (`tLocal < 0.001` and `tLocal - dt <= 0`) starts the movie and the OnMovie ducking sound; once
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

pub fn movie_step(seeking: bool, started: bool, t_local: f32, dt: f32, length: f32) -> MovieStep {
    if seeking {
        return MovieStep::Nothing;
    }
    if !started {
        return if t_local < 0.001 && t_local - dt <= 0.0 {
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

/// `ActionSpeakLine::SetPaused` (0x007CE6B0): the line's sound is paused or resumed only when the actor has no facial animation
/// player and the sound is playing; a face player carries the pause itself. Answers the change to make, `Some(true)` pause.
pub fn speak_line_pause(has_face_player: bool, sound_playing: bool, paused: bool) -> Option<bool> {
    (!has_face_player && sound_playing).then_some(paused)
}

/// The target id that marks a head-tracking action as aimed at the cutscene's henchman: the literal 0xEE6B2800 `ApplyHenchmanActions`
/// compares each head-tracking action's target (+0x28) with (`CMP dword ptr [EAX + 0x28], 0xee6b2800` at 0x007DF2B1), as a signed
/// word, -0x1194D800.
pub const HENCHMAN_TARGET: i32 = -0x1194_d800;

/// An actor's list as `Actor::CreateAction` (0x007DDAA0) and `Actor::AddAction` (0x007DEAC0) build it from the file: an action
/// whose type byte (field 5300; `kind` reads it, 0 where the field is absent) the switch has no case for makes nothing (the
/// bounds test at 0x007DDB00 and the table's default, both to 0x007DDFAB, [`ActionKind::from_number`] none), and `AddAction`
/// pushes only a made action (0x007DEAD6). The others keep the file's order. A dropped action gives the step no time, no
/// category crossing and no update.
pub fn keep_created_actions<A>(actions: &mut Vec<A>, kind: impl Fn(&A) -> u8) {
    actions.retain(|x| ActionKind::from_number(kind(x)).is_some());
}

/// `CutscenePlayer::ApplyHenchmanActions` (0x007DF120), whole, over the actors' action lists (`actors[a]`, the player's +0x1CC
/// vector) with the henchman actor's index and its id (`Actor+0x1C`, the value 0x007DF2C3 stores). `template` is the cut's own
/// henchman list (CutsceneHenchmanActions, +0x230). `kind` reads an action's type byte (+0xC) and `target` its head-tracking
/// target (+0x28). No henchman actor (+0x22C null, 0x007DF12E) does nothing. In order:
/// 1. the henchman's animation actions (type 4, [`ActionKind::PlayAnimation`], the compare at 0x007DF193) are removed from the last
///    down to index 1: the first action is never examined (the loop ends at 0x007DF1AC, and is skipped at 0x007DF155 with fewer
///    than two), whatever its type;
/// 2. each template action is added to the henchman's list (`Actor::AddAction` 0x007DEAC0, at 0x007DF205), so it comes after the
///    actions kept; one of a type `CreateAction` (0x007DDAA0) makes nothing of ([`ActionKind::from_number`] none) is not added
///    (`AddAction` pushes only a made action, 0x007DEAD6);
/// 3. then every actor's actions, the henchman's own now included, from the last down: a head-tracking action (type 28, the compare
///    at 0x007DF2A8) whose target is [`HENCHMAN_TARGET`] (0x007DF2B1) is removed from the henchman's own list (0x007DF2BB, taken
///    through `VectorRemoveValue`) and on any other actor aimed at the henchman's id.
pub fn apply_henchman_actions<A: Clone>(
    actors: &mut [Vec<A>],
    henchman: usize,
    henchman_id: i32,
    template: &[A],
    kind: impl Fn(&A) -> u8,
    target: impl Fn(&mut A) -> &mut i32,
) {
    let Some(own) = actors.get_mut(henchman) else {
        return;
    };
    for i in (1..own.len()).rev() {
        if kind(&own[i]) == ActionKind::PlayAnimation as u8 {
            own.remove(i);
        }
    }
    own.extend(
        template
            .iter()
            .filter(|x| ActionKind::from_number(kind(*x)).is_some())
            .cloned(),
    );
    for (a, list) in actors.iter_mut().enumerate() {
        for i in (0..list.len()).rev() {
            if kind(&list[i]) != ActionKind::Headtracking as u8 || *target(&mut list[i]) != HENCHMAN_TARGET {
                continue;
            }
            if a == henchman {
                list.remove(i);
            } else {
                *target(&mut list[i]) = henchman_id;
            }
        }
    }
}

/// `CutscenePlayer::SetBlockingLoad` (0x007CD010), as the exe computes it: a true value ANDs the flags byte (+0x99) with 1 (it
/// never sets bit 0 itself, and clears the rest), a false one clears bit 0. Bit 0 is read by `AreResourcesLoaded` (0x007D7D50).
/// Paragon loads a cut's resources at once, so nothing waits on it.
pub fn set_blocking_load(flags: u8, value: bool) -> u8 {
    if value { flags & 1 } else { flags & 0xFE }
}

/// Whether `BindObjectToActor` is told to put the creature back when the cut lets go (`Actor::Bind` 0x007E36B0, at 0x007E3815..
/// 0x007E3832): always when the cut has no conversation (+0x23C); in a conversation's line cut only for the party leader and only
/// when the cut's flag at +0x11D is set. The party leader is `PartyLeader` (+0x1E8 of the party).
pub fn bind_put_back(has_conversation: bool, leader_flag: bool, leader: u32, object: u32) -> bool {
    !has_conversation || (leader_flag && leader == object)
}

/// Where `CutscenePlayer::Teardown` (0x007E10A0) leaves an object it bound, by its bind record (0x007E1381..0x007E1553).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TeardownPlace {
    /// Its place and orientation when bound (the record's +4 and +0x10, 0x007E1513..0x007E154E): an object the record
    /// puts back (+0x38, [`bind_put_back`]), and a placeable (slot 0x24 not null, 0x007E138B) whatever the byte.
    Bound,
    /// Where it stands now (`SetPosition` with its own +0x120, 0x007E1503; its orientation untouched): a creature whose
    /// place or orientation is no longer the record's, so something moved it during the cut (a script's jump).
    Current,
    /// Its actor's final place on the stage, its orientation that place's turn flattened (0x007E1402..0x007E14CA): a
    /// creature still exactly where it was bound (`Vector3::Equals` 0x004D4EB0 of both, 0x007E13D5 and 0x007E13FC). Only
    /// here is a creature's attached areas of effect carried to it (`CCCreature::ReattachAreasOfEffect` 0x006B3070,
    /// CALL at 0x007E14FC, for a creature with an area: [`crate::scripting::functions::Functions::carry_attached`]).
    Stage,
}

/// `CutscenePlayer::Teardown` (0x007E10A0), the choice for a bound object: `put_back` its record's byte, `bound` the place and
/// facing the record kept (none: taken as unmoved), the object's own as the world holds them now. None for an object
/// that is neither a creature nor a placeable (both casts null, the `JZ` at 0x007E1359): the teardown passes it by. The
/// exe keeps a record for no such object (`BindObjectToActor` 0x007E30B0 makes one only where a cast answers, the `JZ` at
/// 0x007E312D), so its teardown never meets one.
pub fn teardown_place(
    world: &crate::world::World,
    object: u32,
    put_back: bool,
    bound: Option<(Vec3, f32)>,
) -> Option<TeardownPlace> {
    let o = world.get(object)?;
    match o.kind {
        crate::world::ObjectType::Placeable => Some(TeardownPlace::Bound),
        crate::world::ObjectType::Creature if put_back => Some(TeardownPlace::Bound),
        crate::world::ObjectType::Creature => Some(match bound {
            Some(was) if (o.position, o.facing()) != was => TeardownPlace::Current,
            _ => TeardownPlace::Stage,
        }),
        _ => None,
    }
}

/// `CutscenePlayer::Teardown` (0x007E10A0), [`TeardownPlace::Stage`] (0x007E1402..0x007E14CA): the world place and facing in
/// degrees of the bind record's stage end place (+0x1C and +0x28: the actor's FinalPos and FinalOri, fields 5221 and 5222,
/// which `BindObjectToActor` copies from its +0x100 and +0x110 at 0x007E3292, zero and no turn in a file without them).
/// The place is the stage's (+0xA0) plus the end place turned by the stage's orientation (+0xB0; `RotateVector` CALL
/// 0x007E142D, `ADDPS` at 0x007E144C). The orientation is the stage's times the end turn (`Multiply` CALL 0x007E1455)
/// turning the forward axis (0, 1, 0), its z dropped (0x007E14A0) and the rest normalized (0x007E14A5): a direction on the
/// ground, here its bearing (`Vector3::ToAngle` 0x004EE570), as the world holds a facing. Whether a track moved the actor
/// is not asked.
pub fn teardown_stage_place(stage: (Vec3, Quat), final_position: Vec3, final_orientation: Quat) -> (Vec3, f32) {
    let (stage_position, stage_orientation) = stage;
    let forward = (stage_orientation * final_orientation).rotate(Vec3::Y);
    (
        set_stage_place(final_position, stage_position, stage_orientation),
        Vec3::new(forward.x, forward.y, 0.0).to_angle(),
    )
}

/// `CutscenePlayer::AddActor` (0x007E0D20): an actor whose id (+0x1C) is -1 is dropped at once (destroyed, none answered), any
/// other is kept in the list.
pub fn actor_kept(id: i32) -> bool {
    id != -1
}

/// A new `CutscenePlayer`'s starting values (the two constructors 0x007E26E0 and 0x007E2A70, which differ only in where the file
/// is read from): the field of view its view starts at, 45 degrees (+0x90), its state 2 (+0x94), the frame rate 30 (+4), and the
/// flag at +0x11B on (the mapped creatures' animation sounds are dispatched). The game's own override of the frame rate
/// (`EclipseGame` +0x254) replaces 30 when it is not 0.
pub const PLAYER_DEFAULT_FOV: f32 = 45.0;
pub const PLAYER_DEFAULT_STATE: u32 = 2;
pub fn initial_fps(game_override: f32) -> f32 {
    if game_override != 0.0 { game_override } else { 30.0 }
}

/// What a cut resource must be to load (`CutscenePlayer` constructor 0x007E26E0): longer than 0x1C bytes and headed `GFF V4.0`;
/// anything else leaves the player in state 6 (failed).
pub fn is_cut_header(data: &[u8]) -> bool {
    data.len() > 0x1C && &data[0..4] == b"GFF " && &data[4..8] == b"V4.0"
}

/// `CutscenePlayer::CutscenePlayer` (0x007E26E0): the state (+0x94) the constructor leaves a player of the cut resource
/// `resource` (none where `Resources::Find` finds nothing, 0x007E29ED) in before any load: [`STATE_FAILED`] (0x007E29F1) for
/// none or for data [`is_cut_header`] refuses, else [`PLAYER_DEFAULT_STATE`] (0x007E278F), the data then handed to
/// `CutscenePlayer::Load` (0x007E1910, [`load_state`]) with its resources (`PUSH 1` at 0x007E2A3D).
pub fn cutscene_player(resource: Option<&[u8]>) -> u32 {
    if resource.is_some_and(is_cut_header) {
        PLAYER_DEFAULT_STATE
    } else {
        STATE_FAILED
    }
}

/// `Actor::DispatchMappedCreatureAnimationSounds` (0x007CE560): a mapped creature's clip events are dispatched, sounds only,
/// while the player's flag +0x11B is set ([`load_fires_clip_events`]).
pub fn dispatch_mapped_sounds(mapped: bool, player_flag: bool) -> bool {
    mapped && player_flag
}

/// Part of `CutscenePlayer::Load` (0x007E1910): the player's flag +0x11B, set by the constructors, is the cut's field 5012
/// (0x1394) read as a byte, 1 where the file has none (the default at 0x007E20B2, `ReadByte` at 0x007E20CB), and on for any
/// byte but 0 (`SETNZ` at 0x007E20DB, stored at 0x007E20E1). `field` is the file's byte, none for a file without it.
pub fn load_fires_clip_events(field: Option<u8>) -> bool {
    field.is_none_or(|byte| byte != 0)
}

/// `ActionPlayMovie::Reset` (0x007CE920): outside the seeking state the movie is stopped (its own Stop) and the graphics' movie
/// player released.
pub fn movie_reset_acts(seeking: bool) -> bool {
    !seeking
}

/// `EC::Cutscene::Actor::ActionPlayMovie::Stop` (0x007CE880), a movie action's slot +0xC: the graphics' movie player is
/// stopped (its slot +0x18, CALL at 0x007CE8CF: the host's player, which every call of this asks), the movie's ducking
/// event is stopped (`ForScript_StopSound("audio_categories/ducking/OnMovie")`, CALL 0x005BA100 at 0x007CE8F3) and the
/// action's started byte (+0x44) cleared (0x007CE909: `action`, its actor and action, out of the cut's `started`), so a
/// later run in its start window starts the movie again. It never reads the started byte: it acts on a movie action
/// that never started as on one that plays. Three callers reach it:
/// - `ActionPlayMovie::Update` (0x007CE740) at the movie's length (0x007CE867), for that action ([`player::starts`], which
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
        event: crate::audio::ON_MOVIE.into(),
    }); // CALL 0x005BA100 at 0x007CE8F3
    started.remove(&action); // MOV byte ptr [ESI + 0x44], 0x0 at 0x007CE909
}

/// `EC::Cutscene::Actor::ActionSound::Stop` (0x007CD2D0), a sound action's slot +0xC, as a seek's `Actor::ResetActions`
/// (0x007D0B20) runs it on every action before the seek's step: its instance is stopped (`SoundEventInstance::Stop`, CALL
/// 0x005B9330: the host's) and its started byte (+0x48) cleared (0x007CD2E1: `action`, its actor and action, out of the cut's
/// `started`), so the sound's next live run ([`player::starts`], `ActionSound::Update` 0x007D3100) starts it again from its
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
/// byte (+0x119, [`skip`]) is clear (`SETZ` at 0x007D992A), so a voice attached to a playing face is stopped unless the cut
/// was skipped past its run time; then where the player's +0x1B4 byte (`stop_on_release`, [`player::shows_continue`]) is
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

/// `EC::Cutscene::Actor::ActionSound::~ActionSound` (0x007D91A0), for every sound action of a cut let go: `kept` (the
/// cut's sounds) is emptied and the instances to stop are answered. Each action holding an instance (+0x28, the JZ at
/// 0x007D91DE) takes it off its actor's list (`VectorRemoveValue` at 0x007D91F4) and lets go of it (0x007D922E) on both
/// branches, so the cut holds none after and a later cut's seek, release or emitter never reaches a sound of this one.
/// Where the player's +0x1B4 byte is set (`stop`, the "(Continue.)" flag, [`player::shows_continue`]; the JNZ at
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
        .and_then(|object| world.get(object))
        .filter(|o| o.kind == crate::world::ObjectType::Creature)
        .is_none_or(|o| o.is_active())
}

/// What a SetGore action's level is put on ([`action_set_gore_update`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoreTaker {
    /// The mapped creature's appearance, through `CAppearance::SetGore` (0x00747C40, [`crate::world::Object::set_gore`]: within 0
    /// and 1), which its model then draws as `CCCreature::ApplyGoreLevel` (0x006B73C0) reads it back: 0 with the
    /// `ShowGore` option off ([`crate::rendering::gore::threshold`]).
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
/// straight: every creature of the world has its appearance's gore ([`crate::world::Object::set_gore`]).
pub fn action_set_gore_update(
    world: &crate::world::World,
    object: Option<u32>,
    model: &str,
    creature: &str,
) -> Option<GoreTaker> {
    match object {
        Some(object) => world
            .get(object)
            .filter(|o| o.kind == crate::world::ObjectType::Creature)
            .map(|_| GoreTaker::Appearance(object)),
        None => (model.is_empty() && !creature.is_empty()).then_some(GoreTaker::Model),
    }
}

/// Pausing a cut pauses its sound but never a face: `ActionAnimateFace::SetPaused` (0x007CE990) only fetches the facial player
/// and does nothing with it, and `ActionSpeakLine::SetPaused` leaves the sound alone when there is one.
pub const ANIMATE_FACE_PAUSES: bool = false;

/// The table-6 column a weapon's node is read from, by slot and whether it is drawn (`ActionDrawWeapon::Update` 0x007D1210 into
/// `AttachSlot` 0x007CFDB0): slot 3 (main) 0x48859B70 drawn or 0x7083F7D4 sheathed, slot 4 (off) 0x9CC4A4AF or 0xA4C2C80B. A
/// weapon whose base item has no such cell is left where it hangs (the attach is not made).
pub fn weapon_node_column(main_hand: bool, drawn: bool) -> u32 {
    match (main_hand, drawn) {
        (true, true) => 0x4885_9B70,
        (true, false) => 0x7083_F7D4,
        (false, true) => 0x9CC4_A4AF,
        (false, false) => 0xA4C2_C80B,
    }
}

/// What `UpdatePoseTransition` (0x007CE490) reads and writes of a conversation participant's record: its +8, the pose its last
/// cut actor had (-1 for none), and its +0xC, the time that actor's pose loop last played at. `AddParticipant` (0x007F19E0),
/// `BindParticipant` (0x007F1E90, on a first bind) and `ReleaseParticipant` (0x007F0790) each make them -1 and 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PoseRecord {
    pub pose: i32,
    pub time: f32,
}

impl Default for PoseRecord {
    fn default() -> Self {
        Self { pose: -1, time: 0.0 }
    }
}

/// The pose loop's rate a stripped follower plays its idle at: `ApplyFollowerAniHack` (0x007E33C0) stores 1.0 at +0x4D4
/// (0x007E368A), whatever the file's `CutsceneActorPoseSpeed`.
const HACKED_POSE_RATE: f32 = 1.0;

/// An actor's pose machinery (`EC::Cutscene::Actor` +0x450 to +0x4D8): the pose it holds, the one before, and the timing of the
/// three clips `UpdateFollowerAniHack` (0x007D6140) plays: the entering clip `pose_<previous>` (+0x494), the transition clip
/// `transition_<previous>_<pose>` (+0x4B0) and the pose loop `pose_<pose>` (+0x478), or a stripped follower's idle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PoseTimer {
    /// +0x454: its pose (`CutsceneActorPose`, 5211); None for -1.
    pub pose: Option<i32>,
    /// +0x458: the pose before (`CutsceneActorPreviousPose`, 5219, or the participant's); None for -1.
    pub previous: Option<i32>,
    /// +0x4D8: when the transition begins (`CutsceneActorTransitionDelay`, 5218), 0 where there is none.
    pub start: f32,
    /// +0x4D0: the transition clip's length, 0 until `UpdateFollowerAniHack` takes it from the clip (0x007D61CC).
    pub length: f32,
    /// +0x4D4: the loop's rate (`CutsceneActorPoseSpeed`, 5212).
    pub rate: f32,
    /// +0x4CC: where the loop's time begins: the participant's last loop time, so a creature's pose runs on from line to line.
    pub offset: f32,
    /// The entering clip is named (+0x494's size, +0x4A8, not 0).
    pub entering: bool,
    /// The transition clip is named (+0x4B0's size, +0x4C4, not 0).
    pub transition: bool,
    /// +0x4DF: `ApplyFollowerAniHack` stripped the actor ([`Self::strip`]).
    pub stripped: bool,
}

impl PoseTimer {
    /// As `EC::Cutscene::Actor::Actor` (0x007DFC60) reads them: the pose (0x007E0272), its rate (0x007E0291), the transition's
    /// start (0x007E02F7) and the pose before (0x007E032A); the offset and length 0 (0x007DFEA0, 0x007DFEAD), no clip named but
    /// the loop.
    pub fn constructed(pose: Option<i32>, previous: Option<i32>, start: f32, rate: f32) -> Self {
        Self {
            pose,
            previous,
            start,
            rate,
            ..Self::default()
        }
    }

    /// `ApplyFollowerAniHack` (0x007E33C0) for an actor it strips: no pose and none before (0x007E360C, 0x007E3612), the
    /// entering and transition clips' names emptied (0x007E366B, 0x007E367B), the length and start 0 (0x007E3682, 0x007E3690) and
    /// the rate [`HACKED_POSE_RATE`]; its loop is the entry's idle. It also sets +0x4DF (0x007E345C), which leaves the bind's
    /// transition out ([`Self::update_pose_transition`]).
    pub fn strip(&mut self) {
        *self = Self {
            rate: HACKED_POSE_RATE,
            offset: self.offset,
            stripped: true,
            ..Self::default()
        };
    }

    /// `UpdatePoseTransition` (0x007CE490), at the end of `Actor::Bind` (0x007E3CF4): the transition clip's name emptied
    /// (0x007CE4A2); with a participant `record`, the pose before is the record's where it has one (0x007CE4BC), the record takes
    /// this actor's pose (0x007CE4CB) and the loop's offset is the record's time (0x007CE4CE). Then, unless `ApplyFollowerAniHack`
    /// stripped the actor (+0x4DF, 0x007CE4E4), the length is 0 (0x007CE4F1), and with no pose before or the same one
    /// the transition's start is 0 (0x007CE4F9, 0x007CE549); with another, the entering and transition clips are named
    /// (0x007CE51B, 0x007CE534) and the record's time is 0 (0x007CE542), so the next line's loop starts afresh.
    pub fn update_pose_transition(&mut self, mut record: Option<&mut PoseRecord>) {
        self.transition = false;
        if let Some(r) = record.as_deref_mut() {
            if r.pose != -1 {
                self.previous = Some(r.pose);
            }
            r.pose = self.pose.unwrap_or(-1);
            self.offset = r.time;
        }
        if self.stripped {
            return;
        }
        self.length = 0.0;
        if self.previous.is_none() || self.pose == self.previous {
            self.start = 0.0;
        } else {
            self.entering = true;
            self.transition = true;
            if let Some(r) = record {
                r.time = 0.0;
            }
        }
    }

    /// The entering clip's name (`pose_%d` of the pose before, 0x007CE51B), where it is named.
    pub fn entering_clip(&self) -> Option<String> {
        self.entering.then(|| format!("pose_{}", self.previous.unwrap_or(-1)))
    }

    /// The transition clip's name (`transition_%d_%d` of the pose before and the pose, 0x007CE534), where it is named.
    pub fn transition_clip(&self) -> Option<String> {
        self.transition
            .then(|| format!("transition_{}_{}", self.previous.unwrap_or(-1), self.pose.unwrap_or(-1)))
    }
}

/// What `Actor::UpdateFollowerAniHack` (0x007D6140) plays in a frame for an actor with a pose (+0x450): each clip's
/// `(weight, time)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PoseStep {
    /// Before the transition begins (an entering clip is named and `t < start`, 0x007D6282-0x007D6297): the entering clip.
    Before { enter: (f32, f32) },
    /// While the transition clip runs: the entering clip fading out over its first half second (none past it, when it is
    /// removed, 0x007D63C2) and the transition clip fading in, at its own time since the start.
    Crossfade {
        enter: Option<(f32, f32)>,
        transition: (f32, f32),
    },
    /// The transition has run its length, or there is none: the entering and transition clips removed (0x007D6436,
    /// 0x007D6445) and the loop played.
    Idle { idle: (f32, f32) },
}

/// The fade's length in seconds: the entering clip is weighted down by twice the time since the start (`FADD` 0x007D6347) and
/// removed once that time passes 0.5 (the float at 0x00AE7104, `FCOM` 0x007D6336).
const POSE_FADE: f32 = 0.5;

/// The clips' weights and times (`UpdateFollowerAniHack` 0x007D6140): `blend` (+0x4E4) is the share of the pose the cut's other
/// animations take, each clip weighted from what is left, clamped at 0. The loop's time is `((t - length) - start) * rate +
/// offset` (0x007D64CB-0x007D64E7), the offset 0 once an entering clip is named (0x007D6460); the entering clip plays at
/// `t + offset` (0x007D6299, 0x007D638D), the transition clip at `t - start` (0x007D631C).
///
/// Not ported: for an actor whose creature has an entry in table 289 (+0x4E0, set by `ApplyFollowerAniHack` 0x007E33C0 when
/// the entry is found) the loop's branch also weighs the entity's own roots against the cut's tree, root 1 at `1 - min(blend, 1)` and the
/// cut's tree at `min(blend, 1)` (`AnimBase::SetRootWeightById`, the entity's slot 35: 0x007D652C-0x007D65F2). Paragon plays
/// the cut's clips on the creature's one graph, stopping what it played when the cut prepares it, so it has no second root to
/// weigh (#516).
pub fn follower_pose_step(t: f32, timer: &PoseTimer, blend: f32) -> PoseStep {
    let rest = (1.0 - blend).max(0.0);
    if timer.entering && t < timer.start {
        return PoseStep::Before {
            enter: (rest, t + timer.offset),
        };
    }
    if timer.start + timer.length <= t || !timer.transition {
        let offset = if timer.entering { 0.0 } else { timer.offset };
        return PoseStep::Idle {
            idle: (rest, ((t - timer.length) - timer.start) * timer.rate + offset),
        };
    }
    let d = t - timer.start;
    // `d < 0.5 == (d == 0.5)` holds only past 0.5 (or for NaN): the entering clip is removed.
    let (enter, fade) = if (d < POSE_FADE) == (d == POSE_FADE) {
        (None, 1.0)
    } else {
        let fade = d + d;
        (Some(((rest * (1.0 - fade)).max(0.0), t + timer.offset)), fade)
    };
    PoseStep::Crossfade {
        enter,
        transition: ((rest * fade).max(0.0), d),
    }
}

/// The look-at flags `UpdateFollowerAniHack` (0x007D6140) leaves for the crossing of category 20 after it: once the transition
/// is over (or there is none), +0x15E and +0x161 say whether the loop is played for the first time (0x007D6479, 0x007D647F),
/// and that first time, with no transition named and another pose before, an actor with a look-at is reset to neutral and
/// +0x15F set (0x007D6485-0x007D64C4); while the transition runs, +0x15E is set (0x007D6418). Answers whether the look-at is
/// reset. `loop_begun` is +0x4DC, which the loop's
/// first play sets (`PlayOrUpdateAnimation` 0x007CE330).
pub fn follower_realign(t: f32, timer: &PoseTimer, loop_begun: bool, has_look_at: bool, realign: &mut Realign) -> bool {
    if timer.entering && t < timer.start {
        return false;
    }
    if timer.start + timer.length <= t || !timer.transition {
        let first = !loop_begun;
        realign.offset = first;
        realign.start = first;
        let reset = first && !timer.transition && timer.pose != timer.previous && has_look_at;
        if reset {
            realign.skip_test = true;
        }
        return reset;
    }
    realign.offset = true;
    false
}

/// The rows a release (`Conversation::ReleaseLookAt` 0x007F2800, [`crate::conversation::release_look_at`]) has the creature play, in order:
/// its current row applied again at once (`ReapplyCurrentAnimation` 0x00A5FDA0: the pause where the release made it current,
/// else the row it had, `before` where known, else `now`, the row it plays now), then the row `ReplayEffectAnimation` asks.
pub fn release_rows(shown: crate::conversation::ReleaseShown, before: Option<i32>, now: i32) -> Vec<i32> {
    let current = if shown.pause {
        crate::game::performing::PAUSE_ROW
    } else {
        before.unwrap_or(now)
    };
    std::iter::once(current).chain(shown.replay).collect()
}

/// The follower animation hack's entry for a tag (table 289 follower_ani_hack_tags, its AllowedList's table, filled once at
/// first use into the map 0x00C38E10: FindFollowerAniHackEntry 0x007E2210). Names ending in `*` are prefixes, the rest
/// get `.ani`; each lower-cased.
#[derive(Clone, Debug, Default)]
pub struct AniHack {
    allowed: Vec<String>,
    prefixes: Vec<String>,
    pub idle: String,
}

impl AniHack {
    /// Whether an animation action of this clip file stays (0x007E34B0-0x007E35A3): the exact name, as StringList::Contains
    /// compares, else a prefix in any case.
    pub fn keeps(&self, clip: &str) -> bool {
        self.allowed.iter().any(|a| a == clip)
            || self
                .prefixes
                .iter()
                .any(|p| clip.get(..p.len()).is_some_and(|c| c.eq_ignore_ascii_case(p)))
    }

    pub fn add(&mut self, animation: &str) {
        let lower = animation.to_ascii_lowercase();
        match lower.strip_suffix('*') {
            Some(prefix) => self.prefixes.push(prefix.to_owned()),
            None => self.allowed.push(lower + ".ani"),
        }
    }
}

/// The table `FindFollowerAniHackEntry` (0x007E2210) reads its tags, allowed lists and idles from: `FindTable` of 0x121 at
/// 0x007E2270.
pub const FOLLOWER_ANI_HACK_TABLE: i32 = 289;

/// One row of [`FOLLOWER_ANI_HACK_TABLE`] as `FindFollowerAniHackEntry` (0x007E2210) reads it: its Tag (column 0x88578372),
/// AllowedList (0x30420C44, the name of the table of animations) and IdleAnimation (0x60B54BC5), each as the row writes it,
/// none where the row's cell gives no string (the slot +0x30 read false).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AniHackRow {
    pub tag: Option<String>,
    pub allowed_list: Option<String>,
    pub idle: Option<String>,
}

/// The map 0x00C38E10 `FindFollowerAniHackEntry` (0x007E2210) fills once, at its first call (+0x00C38E08 set at 0x007E25AD
/// whatever it found): an entry by each row's tag **as written** (no lower-casing at 0x007E2389), its idle the row's last
/// (`operator=` 0x007E2390, so a tag of two rows keeps the later idle and gathers both lists), and each non-empty Animation
/// (column 0x43C8D895, 0x007E2410) of the row's AllowedList table [`AniHack::add`]ed (0x007E2449..0x007E2505). A row missing
/// any of its three cells is skipped (0x007E232E..0x007E236E); one whose list table is not there (`FindTableByName` 0x004E0590
/// null, 0x007E23AF) still makes its entry with its idle. `animations` reads a list table's Animation cells in row order, an
/// absent table's as none.
#[derive(Clone, Debug, Default)]
pub struct AniHacks(std::collections::HashMap<String, AniHack>);

impl AniHacks {
    /// The map from the table's rows, in row order.
    pub fn load(rows: impl IntoIterator<Item = AniHackRow>, mut animations: impl FnMut(&str) -> Vec<String>) -> Self {
        let mut map: std::collections::HashMap<String, AniHack> = std::collections::HashMap::new();
        for row in rows {
            let (Some(tag), Some(list), Some(idle)) = (row.tag, row.allowed_list, row.idle) else {
                continue;
            };
            let entry = map.entry(tag).or_default();
            entry.idle = idle;
            for animation in animations(&list).iter().filter(|a| !a.is_empty()) {
                entry.add(animation);
            }
        }
        Self(map)
    }

    /// `EC::Cutscene::Actor::FindFollowerAniHackEntry` (0x007E2210), past the load: the entry of the actor's mapped creature's
    /// tag (+0xB8) in lower case (`ToLowerAscii` 0x004C3970 at 0x007E25CC, then `find`); none with no mapped creature
    /// (`GetMappedCreature` 0x007CDD10 null, 0x007E25BF) or no entry of that key, so a row whose tag has a capital is never
    /// found.
    pub fn find_follower_ani_hack_entry(&self, creature_tag: Option<&str>) -> Option<&AniHack> {
        self.0.get(&creature_tag?.to_ascii_lowercase())
    }
}

/// The share of the screen's height each bar takes, in percent, for a window's aspect.
pub fn letterbox(aspect: f32) -> f32 {
    ((1.0 - aspect / (16.0 / 9.0)) * 50.0).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: a row of table 289 with all three cells.
    fn hack_row(tag: &str, list: &str, idle: &str) -> AniHackRow {
        AniHackRow {
            tag: Some(tag.into()),
            allowed_list: Some(list.into()),
            idle: Some(idle.into()),
        }
    }

    /// Fixture: the map from rows, the list tables `lists` gives by name (an absent one as none).
    fn hacks(rows: Vec<AniHackRow>, lists: &[(&str, &[&str])]) -> AniHacks {
        AniHacks::load(rows, |name| {
            lists
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, a)| a.iter().map(|s| s.to_string()).collect())
                .unwrap_or_default()
        })
    }

    /// 0x007E25BF: with no mapped creature (`GetMappedCreature` 0x007CDD10 null) there is no entry, even where the map has rows.
    #[test]
    fn find_follower_ani_hack_entry_0x007e2210_no_mapped_creature_has_no_entry() {
        let map = hacks(vec![hack_row("gen00fl_alistair", "list", "idle")], &[]);
        assert!(map.find_follower_ani_hack_entry(None).is_none());
        assert!(map.find_follower_ani_hack_entry(Some("gen00fl_alistair")).is_some());
    }

    /// 0x007E25CC: the creature's tag is lower-cased (`ToLowerAscii` 0x004C3970) before the find.
    #[test]
    fn find_follower_ani_hack_entry_0x007e2210_lowercases_the_creatures_tag() {
        let map = hacks(vec![hack_row("gen00fl_alistair", "list", "idle")], &[]);
        let entry = map.find_follower_ani_hack_entry(Some("GEN00FL_Alistair"));
        assert_eq!(entry.map(|e| e.idle.as_str()), Some("idle"));
    }

    /// 0x007E2389: a row is keyed by its Tag as written; the lookup's key is lower case, so a tag with a capital is never found,
    /// whatever case the creature's tag has.
    #[test]
    fn find_follower_ani_hack_entry_0x007e2210_a_row_tagged_with_a_capital_is_never_found() {
        let map = hacks(vec![hack_row("Gen00fl_Alistair", "list", "idle")], &[]);
        for tag in ["Gen00fl_Alistair", "gen00fl_alistair", "GEN00FL_ALISTAIR"] {
            assert!(map.find_follower_ani_hack_entry(Some(tag)).is_none(), "{tag}");
        }
    }

    /// 0x007E260A: a creature whose tag has no row has no entry.
    #[test]
    fn find_follower_ani_hack_entry_0x007e2210_a_tag_with_no_row_has_no_entry() {
        let map = hacks(vec![hack_row("gen00fl_alistair", "list", "idle")], &[]);
        assert!(map.find_follower_ani_hack_entry(Some("gen00fl_morrigan")).is_none());
        assert!(
            hacks(vec![], &[])
                .find_follower_ani_hack_entry(Some("gen00fl_alistair"))
                .is_none()
        );
    }

    /// 0x007E2390: two rows of one tag fill one entry: the later row's idle, both rows' lists.
    #[test]
    fn find_follower_ani_hack_entry_0x007e2210_rows_of_one_tag_share_an_entry_with_the_later_idle() {
        let map = hacks(
            vec![hack_row("dog", "first", "idle_a"), hack_row("dog", "second", "idle_b")],
            &[("first", &["sit"]), ("second", &["bark"])],
        );
        let entry = map.find_follower_ani_hack_entry(Some("dog")).expect("the tag's entry");
        assert_eq!(entry.idle, "idle_b");
        assert!(entry.keeps("sit.ani") && entry.keeps("bark.ani"));
    }

    /// 0x007E24BC..0x007E2505: a name without `*` is lower-cased and given `.ani`, and only that exact clip is kept.
    #[test]
    fn find_follower_ani_hack_entry_0x007e2210_a_plain_name_keeps_its_ani_exactly() {
        let map = hacks(vec![hack_row("dog", "list", "idle")], &[("list", &["Dog_Sit"])]);
        let entry = map.find_follower_ani_hack_entry(Some("dog")).expect("the tag's entry");
        assert!(entry.keeps("dog_sit.ani"));
        assert!(!entry.keeps("dog_sit"), "the name is given .ani");
        assert!(!entry.keeps("dog_sit_long.ani"), "a plain name is no prefix");
    }

    /// 0x007E244F..0x007E24A0: a name ending in `*` is lower-cased and kept without it as a prefix: any clip beginning so stays.
    #[test]
    fn find_follower_ani_hack_entry_0x007e2210_a_starred_name_is_a_prefix() {
        let map = hacks(vec![hack_row("dog", "list", "idle")], &[("list", &["Dog_Bark*"])]);
        let entry = map.find_follower_ani_hack_entry(Some("dog")).expect("the tag's entry");
        assert!(entry.keeps("dog_bark_01.ani"));
        assert!(entry.keeps("dog_bark.ani"));
        assert!(!entry.keeps("dog_sit.ani"));
        assert!(
            !entry.keeps("dog_bar.ani"),
            "the whole prefix, without the star, must begin the clip"
        );
    }

    /// 0x007E2410: an empty Animation cell adds nothing, so no clip named `.ani` is kept and nothing is a prefix of all.
    #[test]
    fn find_follower_ani_hack_entry_0x007e2210_an_empty_animation_adds_nothing() {
        let map = hacks(vec![hack_row("dog", "list", "idle")], &[("list", &["", "sit"])]);
        let entry = map.find_follower_ani_hack_entry(Some("dog")).expect("the tag's entry");
        assert!(!entry.keeps(".ani"));
        assert!(!entry.keeps("bark.ani"));
        assert!(entry.keeps("sit.ani"));
    }

    /// 0x007E232E, 0x007E234E, 0x007E236E: a row whose Tag, AllowedList or IdleAnimation gives no string makes no entry.
    #[test]
    fn find_follower_ani_hack_entry_0x007e2210_a_row_missing_a_cell_makes_no_entry() {
        let full = hack_row("dog", "list", "idle");
        let missing = [
            AniHackRow {
                tag: None,
                ..full.clone()
            },
            AniHackRow {
                allowed_list: None,
                ..full.clone()
            },
            AniHackRow {
                idle: None,
                ..full.clone()
            },
        ];
        for row in missing {
            let map = hacks(vec![row.clone()], &[("list", &["sit"])]);
            assert!(map.find_follower_ani_hack_entry(Some("dog")).is_none(), "{row:?}");
        }
    }

    /// 0x007E2389 before 0x007E23AF: a row whose AllowedList table is not there still makes its entry, with its idle and
    /// nothing kept.
    #[test]
    fn find_follower_ani_hack_entry_0x007e2210_an_absent_list_table_still_makes_the_entry() {
        let map = hacks(vec![hack_row("dog", "missing", "idle")], &[]);
        let entry = map.find_follower_ani_hack_entry(Some("dog")).expect("the tag's entry");
        assert_eq!(entry.idle, "idle");
        assert!(!entry.keeps("sit.ani"));
    }

    /// Fixture: a cut resource of `len` bytes headed `head` (the rest zero).
    fn cut_bytes(head: &[u8], len: usize) -> Vec<u8> {
        let mut data = head.to_vec();
        data.resize(len, 0);
        data
    }

    /// 0x007E29ED..0x007E29F1: no resource found, the player is failed (state 6).
    #[test]
    fn cutscene_player_0x007e26e0_a_cut_not_found_fails() {
        assert_eq!(cutscene_player(None), STATE_FAILED);
    }

    /// `CMP EBP, 0x1C; JBE` at 0x007E2A1C: the data must be longer than 0x1C bytes; 0x1C itself fails, one more loads.
    #[test]
    fn cutscene_player_0x007e26e0_a_cut_of_0x1c_bytes_or_fewer_fails() {
        assert_eq!(
            cutscene_player(Some(cut_bytes(b"GFF V4.0", 0x1C).as_slice())),
            STATE_FAILED
        );
        assert_eq!(
            cutscene_player(Some(cut_bytes(b"GFF V4.0", 8).as_slice())),
            STATE_FAILED
        );
        assert_eq!(cutscene_player(Some(&[][..])), STATE_FAILED);
        assert_eq!(
            cutscene_player(Some(cut_bytes(b"GFF V4.0", 0x1D).as_slice())),
            PLAYER_DEFAULT_STATE
        );
    }

    /// 0x007E2A1E, 0x007E2A26: the first word must be `GFF ` (0x20464647) and the second `V4.0` (0x302E3456), byte for byte.
    #[test]
    fn cutscene_player_0x007e26e0_a_cut_not_headed_gff_v4_0_fails() {
        for head in [
            b"GFF V4.1",
            b"GFF V3.2",
            b"gff V4.0",
            b"GFF v4.0",
            b"ERF V4.0",
            b"GFFV4.0 ",
        ] {
            assert_eq!(
                cutscene_player(Some(cut_bytes(head, 0x40).as_slice())),
                STATE_FAILED,
                "{head:?}"
            );
        }
        assert_eq!(0x2046_4647u32.to_le_bytes(), *b"GFF ");
        assert_eq!(0x302E_3456u32.to_le_bytes(), *b"V4.0");
    }

    /// 0x007E2A3D..0x007E2A46: a cut that passes is left in the constructor's state for `Load` 0x007E1910, whose own state
    /// ([`load_state`]) then stands: loaded, or failed where its area is required and none is current.
    #[test]
    fn cutscene_player_0x007e26e0_a_good_cut_is_handed_to_the_load() {
        let state = cutscene_player(Some(cut_bytes(b"GFF V4.0", 0x40).as_slice()));
        assert_eq!(state, PLAYER_DEFAULT_STATE);
        assert_ne!(state, STATE_FAILED);
        assert_eq!(load_state(true, true), STATE_LOADED);
        assert_eq!(load_state(true, false), STATE_FAILED);
    }

    /// `CutscenePlayer::CutscenePlayer` 0x007E2A70 (a cut held in a conversation, `MakeLineCutscene` 0x007F0960) hands its
    /// struct to `Load` 0x007E1910 at once (0x007E2D4D): no size or header test, so its state is [`load_state`]'s alone, a
    /// load wherever the area allows, though the same bytes on their own would fail [`cutscene_player`]'s test.
    #[test]
    fn cutscene_player_0x007e2a70_a_struct_cut_is_loaded_with_no_header_test() {
        assert_eq!(
            cutscene_player(Some(cut_bytes(b"GFF V4.0", 0x1C).as_slice())),
            STATE_FAILED
        );
        assert_eq!(load_state(false, false), STATE_LOADED);
        assert_eq!(load_state(true, true), STATE_LOADED);
        assert_eq!(load_state(true, false), STATE_FAILED, "Load's own failure still stands");
    }

    /// 0x007E278F: a new player is in state 2, neither loaded (0), playing, failed nor ending.
    #[test]
    fn cutscene_player_0x007e26e0_starts_in_state_2() {
        assert_eq!(PLAYER_DEFAULT_STATE, 2);
        for other in [STATE_LOADED, STATE_PLAYING, STATE_SEEKING, STATE_FAILED, STATE_ENDING] {
            assert_ne!(PLAYER_DEFAULT_STATE, other);
        }
    }

    /// 0x007E2783: the view's field of view starts at 45 degrees (the float 0x42340000 at 0x00B1D57C).
    #[test]
    fn cutscene_player_0x007e26e0_starts_its_view_at_45_degrees() {
        assert_eq!(PLAYER_DEFAULT_FOV, f32::from_bits(0x4234_0000));
        assert_eq!(PLAYER_DEFAULT_FOV, 45.0);
    }

    /// 0x007E270D, 0x007E2982..0x007E29AA: the frame rate starts at 30 (0x41F00000 at 0x00ADEBCC), replaced by the game's
    /// +0x254 where that is not 0.
    #[test]
    fn cutscene_player_0x007e26e0_starts_at_30_fps_unless_the_game_overrides() {
        assert_eq!(initial_fps(0.0), f32::from_bits(0x41F0_0000));
        assert_eq!(initial_fps(-0.0), 30.0, "-0 compares equal to 0 (FCOMP, 0x007E2992)");
        assert_eq!(initial_fps(24.0), 24.0);
        assert_eq!(initial_fps(60.0), 60.0);
    }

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
        let line = step_times([made(ActionKind::SpeakLine)], [], &[], 1.5, 3.0);
        assert_eq!(line, [3.0]);
        let movie = step_times([made(ActionKind::PlayMovie)], [], &[], 1.5, 3.0);
        assert_eq!(movie, [2.0, 3.0]);
    }

    /// Whether two vectors agree to within float rounding.
    fn near(a: Vec3, b: Vec3) -> bool {
        (a.x - b.x).abs() < 1e-5 && (a.y - b.y).abs() < 1e-5 && (a.z - b.z).abs() < 1e-5
    }

    /// Whether two turns agree to within float rounding.
    fn near_turn(a: Quat, b: Quat) -> bool {
        (a.x - b.x).abs() < 1e-5 && (a.y - b.y).abs() < 1e-5 && (a.z - b.z).abs() < 1e-5 && (a.w - b.w).abs() < 1e-5
    }

    /// Fixture: an actor's place and turn before the blend list is resolved.
    fn standing_at() -> Placed {
        Placed {
            position: Vec3::new(10.0, -2.0, 1.0),
            orientation: Quat::from_rotation_z(0.4),
        }
    }

    /// 0x007D8312..0x007D8321: the float sum of the weights is compared with the double 1e-6 at 0x00B231B0, strictly; at
    /// or below it nothing moves (a lone weight of 0, an empty list, a sum of the float nearest 1e-6, which is below the
    /// double), above it the list applies.
    #[test]
    fn apply_blend_gads_0x007d8240_applies_only_above_the_minimum() {
        let entry = |w: f32| (w, Vec3::new(3.0, 0.0, 0.0), Quat::from_rotation_x(0.5));
        for list in [
            vec![],
            vec![entry(0.0)],
            vec![entry(BLEND_WEIGHT_MIN as f32)],
            vec![entry(0.0), entry(0.0)],
        ] {
            let mut placed = standing_at();
            let mut blend = list;
            assert!(!apply_blend_gads(Some(&mut placed), Quat::IDENTITY, &mut blend));
            assert_eq!(placed.position, standing_at().position);
            assert_eq!(placed.orientation, standing_at().orientation);
        }
        let mut placed = standing_at();
        let mut blend = vec![entry(2.0 * BLEND_WEIGHT_MIN as f32)];
        assert!(apply_blend_gads(Some(&mut placed), Quat::IDENTITY, &mut blend));
        assert!(
            near(placed.position, Vec3::new(13.0, -2.0, 1.0)),
            "{:?}",
            placed.position
        );
    }

    /// 0x007D82FF..0x007D830C: the sum is stored as a float after each weight (`FSTP float`), in list order from 0. Two
    /// weights of 1 after 16777216 each round away, so the first entry's share is exactly 1; a sum kept wider would be
    /// 16777218 and the share less.
    #[test]
    fn apply_blend_gads_0x007d8240_sums_the_weights_in_order_as_a_float() {
        let big = 16_777_216.0;
        let mut placed = Placed {
            position: Vec3::ZERO,
            orientation: Quat::IDENTITY,
        };
        let mut blend = vec![
            (big, Vec3::new(big, 0.0, 0.0), Quat::IDENTITY),
            (1.0, Vec3::ZERO, Quat::IDENTITY),
            (1.0, Vec3::ZERO, Quat::IDENTITY),
        ];
        assert!(apply_blend_gads(Some(&mut placed), Quat::IDENTITY, &mut blend));
        assert!((placed.position.x - big).abs() < 0.5, "{:?}", placed.position);
    }

    /// FDIV at 0x007D83C2: each entry's share is its weight over the sum, so a lone entry of any weight applies whole and
    /// entries split the move by their weights.
    #[test]
    fn apply_blend_gads_0x007d8240_shares_by_weight_over_the_sum() {
        let mut placed = standing_at();
        let mut blend = vec![(0.01, Vec3::new(5.0, 0.0, 0.0), Quat::IDENTITY)];
        apply_blend_gads(Some(&mut placed), Quat::IDENTITY, &mut blend);
        assert!(
            near(placed.position, Vec3::new(15.0, -2.0, 1.0)),
            "{:?}",
            placed.position
        );
        let mut placed = standing_at();
        let mut blend = vec![
            (1.0, Vec3::new(4.0, 0.0, 0.0), Quat::IDENTITY),
            (3.0, Vec3::new(0.0, 8.0, 0.0), Quat::IDENTITY),
        ];
        apply_blend_gads(Some(&mut placed), Quat::IDENTITY, &mut blend);
        // (4, 0, 0) x 1/4 + (0, 8, 0) x 3/4.
        assert!(
            near(placed.position, Vec3::new(11.0, 4.0, 1.0)),
            "{:?}",
            placed.position
        );
        // A turn at half share: slerp(identity, q, 1/2).
        let q = Quat::from_rotation_x(0.8);
        let mut placed = standing_at();
        let mut blend = vec![(1.0, Vec3::ZERO, q), (1.0, Vec3::ZERO, Quat::IDENTITY)];
        apply_blend_gads(Some(&mut placed), Quat::IDENTITY, &mut blend);
        assert!(near_turn(
            placed.orientation,
            Quat::IDENTITY.slerp(q, 0.5) * standing_at().orientation
        ));
    }

    /// 0x007D842A..0x007D8448: the share of the position is added to the stage-local place and set back by `SetStagePlace`,
    /// so the world place gains the position turned by the stage's turn; the stored position is not turned before.
    #[test]
    fn apply_blend_gads_0x007d8240_moves_the_place_in_the_stage_frame() {
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let mut placed = standing_at();
        let mut blend = vec![(1.0, Vec3::new(2.0, 0.0, 0.0), Quat::IDENTITY)];
        apply_blend_gads(Some(&mut placed), quarter, &mut blend);
        assert!(
            near(placed.position, Vec3::new(10.0, 0.0, 1.0)),
            "{:?}",
            placed.position
        );
    }

    /// 0x007D8456..0x007D8474: the slerped turn multiplies the stage-local turn on the left and is set back stage-local, so
    /// the world turn is `stage x slerp x conj(stage) x cur`, not `slerp x cur`.
    #[test]
    fn apply_blend_gads_0x007d8240_turns_in_the_stage_frame() {
        let stage = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let q = Quat::from_rotation_x(0.5);
        let mut placed = standing_at();
        let mut blend = vec![(1.0, Vec3::ZERO, q)];
        apply_blend_gads(Some(&mut placed), stage, &mut blend);
        let cur = standing_at().orientation;
        let expected = stage * (q * get_stage_local_orientation(cur, stage));
        assert!(near_turn(placed.orientation, expected), "{:?}", placed.orientation);
        assert!(near_turn(expected, Quat::from_rotation_y(0.5) * cur));
        assert!(!near_turn(placed.orientation, q * cur));
    }

    /// 0x007D8360..0x007D847C: the entries apply in list order, each from what the one before left, so a later entry's
    /// turn lands on the left of an earlier one's.
    #[test]
    fn apply_blend_gads_0x007d8240_applies_in_list_order() {
        let (a, b) = (Quat::from_rotation_x(0.6), Quat::from_rotation_z(0.6));
        let half = |q: Quat| Quat::IDENTITY.slerp(q, 0.5);
        let mut placed = standing_at();
        let mut blend = vec![(1.0, Vec3::new(2.0, 0.0, 0.0), a), (1.0, Vec3::new(0.0, 2.0, 0.0), b)];
        apply_blend_gads(Some(&mut placed), Quat::IDENTITY, &mut blend);
        let cur = standing_at().orientation;
        assert!(
            near_turn(placed.orientation, half(b) * half(a) * cur),
            "{:?}",
            placed.orientation
        );
        assert!(!near_turn(placed.orientation, half(a) * half(b) * cur));
        assert!(
            near(placed.position, Vec3::new(11.0, -1.0, 1.0)),
            "{:?}",
            placed.position
        );
    }

    /// `_Tidy` CALL 0x007D8485: the list is emptied whether or not its weights passed the minimum.
    #[test]
    fn apply_blend_gads_0x007d8240_always_empties_the_list() {
        let mut placed = standing_at();
        let mut blend = vec![(0.0, Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY)];
        apply_blend_gads(Some(&mut placed), Quat::IDENTITY, &mut blend);
        assert!(blend.is_empty());
        let mut blend = vec![(1.0, Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY)];
        apply_blend_gads(Some(&mut placed), Quat::IDENTITY, &mut blend);
        assert!(blend.is_empty());
        let mut blend = vec![(1.0, Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY)];
        assert!(apply_blend_gads(None, Quat::IDENTITY, &mut blend));
        assert!(blend.is_empty());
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

    /// `CMP [player+0x1B4], 0` / `JZ` at 0x007D9944: `CancelFadeOut` only where +0x1B4 is set, whatever +0x119; the
    /// skipped byte does not reach the fade.
    #[test]
    fn action_animate_face_destructor_cancels_the_fade_only_where_0x1b4_is_set() {
        for skipped in [false, true] {
            assert!(action_animate_face_destructor(skipped, true).cancel_fade);
            assert!(!action_animate_face_destructor(skipped, false).cancel_fade);
        }
    }

    /// `CutscenePlayer::Skip` 0x007CD0F0: +0x119 set where the run time (+8) is at or before the time shown (+0xC),
    /// equal included (`TEST AH, 0x41` takes C3); not where the time shown is short of it.
    #[test]
    fn skip_sets_skipped_only_where_the_time_shown_has_reached_the_run_time() {
        assert!(skip(10.0, 10.0).set_skipped);
        assert!(skip(10.0, 10.5).set_skipped);
        assert!(!skip(10.0, 9.9).set_skipped);
        assert!(
            !skip(10.0, 0.0).set_skipped,
            "a skip early in the cut leaves +0x119 clear"
        );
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

    /// `GetStageLocalOrientation` (0x007CF6F0): conj(stage) x world, the conjugate the first operand of `Multiply`.
    #[test]
    fn stage_local_orientation_is_conjugate_times_world() {
        let stage = Quat::from_yaw_pitch_roll(40.0, 10.0, -5.0);
        let world = Quat::from_yaw_pitch_roll(-30.0, 20.0, 15.0);
        assert_eq!(get_stage_local_orientation(world, stage), stage.conjugate() * world);
    }

    #[test]
    fn stage_local_orientation_conjugate_is_left_operand() {
        let stage = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let world = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        let local = get_stage_local_orientation(world, stage);
        assert!(near_turn(local, stage.conjugate() * world), "{local:?}");
        assert!(!near_turn(local, world * stage.conjugate()), "{local:?}");
    }

    #[test]
    fn stage_local_orientation_identity_either_side() {
        let world = Quat::from_yaw_pitch_roll(-30.0, 20.0, 15.0);
        assert!(near_turn(get_stage_local_orientation(world, Quat::IDENTITY), world));
        let stage = Quat::from_yaw_pitch_roll(40.0, 10.0, -5.0);
        assert!(near_turn(get_stage_local_orientation(stage, stage), Quat::IDENTITY));
    }

    /// The inverse of `SetStageLocalOrientation` (0x007CF6B0, stage x local), both ways.
    #[test]
    fn stage_local_orientation_undoes_set() {
        let stage = Quat::from_yaw_pitch_roll(70.0, -20.0, 10.0);
        let local = Quat::from_yaw_pitch_roll(30.0, 15.0, 5.0);
        assert!(near_turn(get_stage_local_orientation(stage * local, stage), local));
        let world = Quat::from_yaw_pitch_roll(-60.0, 5.0, 25.0);
        assert!(near_turn(stage * get_stage_local_orientation(world, stage), world));
    }

    /// `Quaternion::Conjugate` (0x004CBCB0) only negates x, y and z: a stage turn that is not unit is not inverted, and
    /// scales the result by its squared length.
    #[test]
    fn stage_local_orientation_uses_conjugate_not_inverse() {
        let stage = Quat::from_xyzw(0.0, 0.0, 0.0, 2.0);
        let world = Quat::from_yaw_pitch_roll(-30.0, 20.0, 15.0);
        let local = get_stage_local_orientation(world, stage);
        let doubled = Quat::from_xyzw(world.x * 2.0, world.y * 2.0, world.z * 2.0, world.w * 2.0);
        assert!(near_turn(local, doubled), "{local:?}");
    }

    /// `SetStagePlace` (0x007D0660): the stage's place plus the local place turned by the stage's orientation.
    #[test]
    fn set_stage_place_is_stage_plus_turned_local() {
        let stage = Vec3::new(1.0, -2.0, 3.0);
        let turn = Quat::from_yaw_pitch_roll(40.0, 10.0, -5.0);
        let local = Vec3::new(2.0, 0.5, -1.0);
        assert_eq!(set_stage_place(local, stage, turn), stage + turn.rotate(local));
        assert_eq!(set_stage_place(local, stage, Quat::IDENTITY), Vec3::new(3.0, -1.5, 2.0));
    }

    /// The local place is turned and the stage's place added after, untouched by the turn.
    #[test]
    fn set_stage_place_turns_local_then_adds_stage() {
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let stage = Vec3::new(1.0, 0.0, 0.0);
        let world = set_stage_place(Vec3::new(2.0, 0.0, 0.0), stage, quarter);
        assert!(near(world, Vec3::new(1.0, 2.0, 0.0)), "{world:?}");
        assert!(!near(world, quarter.rotate(Vec3::new(3.0, 0.0, 0.0))), "{world:?}");
    }

    /// The inverse of `GetStageLocalPosition` (0x007CF640), both ways.
    #[test]
    fn set_stage_place_undoes_get_stage_local_position() {
        let stage = Vec3::new(10.0, -4.0, 2.5);
        let turn = Quat::from_yaw_pitch_roll(70.0, -20.0, 10.0);
        let world = Vec3::new(3.0, 7.0, -1.0);
        assert!(near(
            set_stage_place(get_stage_local_position(world, stage, turn), stage, turn),
            world
        ));
        let local = Vec3::new(-2.0, 1.0, 4.0);
        assert!(near(
            get_stage_local_position(set_stage_place(local, stage, turn), stage, turn),
            local
        ));
    }

    #[test]
    fn stage_local_position_unturned_stage_is_world_less_stage() {
        let local = get_stage_local_position(Vec3::new(5.0, -2.0, 7.0), Vec3::new(1.0, 3.0, 2.0), Quat::IDENTITY);
        assert_eq!(local, Vec3::new(4.0, -5.0, 5.0));
    }

    #[test]
    fn stage_local_position_at_stage_is_origin_whatever_turn() {
        let stage = Vec3::new(10.0, -4.0, 2.5);
        for turn in [
            Quat::IDENTITY,
            Quat::from_rotation_z(1.0),
            Quat::from_yaw_pitch_roll(30.0, 20.0, 10.0),
        ] {
            assert!(near(get_stage_local_position(stage, stage, turn), Vec3::ZERO));
        }
    }

    #[test]
    fn stage_local_position_turns_back_by_stage_orientation() {
        // A stage turned a quarter about Z: what lies along its local +X lies along world +Y, so +Y comes back as +X.
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let local = get_stage_local_position(Vec3::new(0.0, 2.0, 0.0), Vec3::ZERO, quarter);
        assert!(near(local, Vec3::new(2.0, 0.0, 0.0)), "{local:?}");
        // Not turned forward: the conjugate, not the stage's own turn (that would give -X).
        assert!(!near(local, quarter.rotate(Vec3::new(0.0, 2.0, 0.0))));
    }

    #[test]
    fn stage_local_position_subtracts_before_turning() {
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let stage = Vec3::new(1.0, 0.0, 0.0);
        let world = Vec3::new(1.0, 3.0, 4.0);
        let local = get_stage_local_position(world, stage, quarter);
        assert!(near(local, Vec3::new(3.0, 0.0, 4.0)), "{local:?}");
        // The stage's place turned back on gives the world place again.
        assert!(near(stage + quarter.rotate(local), world));
        // Turning first and subtracting after would give another place.
        assert!(!near(local, quarter.conjugate().rotate(world) - stage));
    }

    /// Fixture for `ActionChangeVisibility::Reset` (0x007D44D0): a world with one object of `kind` in an area, its active
    /// byte and its pending deactivation as given.
    fn reset_world(kind: crate::world::ObjectType, active: bool, deactivating: bool) -> (crate::world::World, u32) {
        let mut w = crate::world::World::default();
        let area = w.add(crate::world::ObjectType::Area, "area", "area", w.module(), Vec3::ZERO);
        let object = w.add(kind, "c", "c", area, Vec3::ZERO);
        let o = w.get_mut(object).unwrap();
        o.active = active;
        o.deactivating = deactivating;
        (w, object)
    }

    /// 0x007D44E7, 0x007D44EC: a mapped creature's `IsActive` (0x00699FA0) is what `SetVisible` is given; an active creature
    /// with no deactivation pending is set visible.
    #[test]
    fn action_change_visibility_reset_0x007d44d0_an_active_creature_is_visible() {
        let (w, c) = reset_world(crate::world::ObjectType::Creature, true, false);
        assert!(action_change_visibility_reset(&w, Some(c)));
    }

    /// 0x007D44E7: a mapped creature whose active byte is clear (0x00699FA0 answers 0 at 0x00699FA7) is set not visible.
    #[test]
    fn action_change_visibility_reset_0x007d44d0_an_inactive_creature_is_not_visible() {
        let (w, c) = reset_world(crate::world::ObjectType::Creature, false, false);
        assert!(!action_change_visibility_reset(&w, Some(c)));
    }

    /// 0x007D44E7 calls `IsActive` (0x00699FA0), which also asks the pending deactivation (0x00699FA9): an active creature
    /// with one pending is set not visible.
    #[test]
    fn action_change_visibility_reset_0x007d44d0_a_pending_deactivation_is_not_visible() {
        let (w, c) = reset_world(crate::world::ObjectType::Creature, true, true);
        assert!(!action_change_visibility_reset(&w, Some(c)));
    }

    /// 0x007CFCA0 with a creature mapped (`GetMappedCreature` 0x007CDD10 non-null, 0x007CFCAE): the creature's appearance
    /// takes the level (`CAppearance::SetGore` at 0x007CFCC3), whatever names the actor's file gives it.
    #[test]
    fn action_set_gore_update_0x007cfca0_a_mapped_creatures_appearance_takes_the_level() {
        let (w, c) = reset_world(crate::world::ObjectType::Creature, true, false);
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
        let (mut w, c) = reset_world(crate::world::ObjectType::Creature, true, false);
        for (level, stored) in [(0.25, 0.25), (-0.5, 0.0), (2.0, 1.0), (1.0, 1.0)] {
            let Some(GoreTaker::Appearance(taker)) = action_set_gore_update(&w, Some(c), "", "") else {
                panic!("the mapped creature takes it");
            };
            w.get_mut(taker).unwrap().set_gore(level);
            assert_eq!(w.get(c).unwrap().gore, stored, "level {level}");
        }
    }

    /// 0x007CFCB0 then 0x007CFCE5: an object id that names no creature (`GetCreatureById` 0x005D58C0 answers none) has
    /// `GetEntity` (0x007CF410) repeat the lookup and answer null, so nothing takes the level, not even a figure the
    /// actor's names would give.
    #[test]
    fn action_set_gore_update_0x007cfca0_an_id_that_names_no_creature_takes_nothing() {
        let (w, placeable) = reset_world(crate::world::ObjectType::Placeable, true, false);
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
        let (w, _) = reset_world(crate::world::ObjectType::Creature, true, false);
        assert_eq!(action_set_gore_update(&w, None, "", "template"), Some(GoreTaker::Model));
    }

    /// An unmapped actor that names a model has the bare model at +0x154 (0x007E38B5, 0x007E38F7) and no figure at +0x1E0,
    /// template or not (the JZ at 0x007E388D skips the template): `GetEntity` answers null and nothing takes the level.
    #[test]
    fn action_set_gore_update_0x007cfca0_an_unmapped_actor_that_names_a_model_takes_nothing() {
        let (w, _) = reset_world(crate::world::ObjectType::Creature, true, false);
        assert_eq!(action_set_gore_update(&w, None, "model", ""), None);
        assert_eq!(action_set_gore_update(&w, None, "model", "template"), None);
    }

    /// An unmapped actor with no model name and no template (+0x1D8 zero, the JZ at 0x007E3909) has no figure: nothing
    /// takes the level.
    #[test]
    fn action_set_gore_update_0x007cfca0_an_unmapped_actor_with_no_names_takes_nothing() {
        let (w, _) = reset_world(crate::world::ObjectType::Creature, true, false);
        assert_eq!(action_set_gore_update(&w, None, "", ""), None);
    }

    /// 0x007D44DD, 0x007D44F7: with nothing mapped to the actor (`GetMappedCreature` 0x007CDD10 answers none) the actor is
    /// set visible.
    #[test]
    fn action_change_visibility_reset_0x007d44d0_nothing_mapped_is_visible() {
        let (w, _) = reset_world(crate::world::ObjectType::Creature, false, false);
        assert!(action_change_visibility_reset(&w, None));
    }

    /// `GetCreatureById` (0x005D58C0, the type test at 0x005D58EF) answers none for an object that is no creature, so the
    /// actor is set visible (0x007D44F7) whatever that object's own activity.
    #[test]
    fn action_change_visibility_reset_0x007d44d0_an_object_that_is_no_creature_is_visible() {
        for (active, deactivating) in [(false, false), (true, true), (true, false)] {
            let (w, p) = reset_world(crate::world::ObjectType::Placeable, active, deactivating);
            assert!(action_change_visibility_reset(&w, Some(p)));
        }
    }

    /// `GetCreatureById` (0x005D58C0) finds no object for the id (0x005D58EA): the actor is set visible (0x007D44F7).
    #[test]
    fn action_change_visibility_reset_0x007d44d0_an_id_of_no_object_is_visible() {
        let (mut w, c) = reset_world(crate::world::ObjectType::Creature, false, false);
        w.destroy(c);
        assert!(action_change_visibility_reset(&w, Some(c)));
    }

    /// 0x007D44D0 writes nothing itself: the creature's activity is as it was after the ask, and no effects are asked for.
    #[test]
    fn action_change_visibility_reset_0x007d44d0_changes_nothing() {
        let (w, c) = reset_world(crate::world::ObjectType::Creature, true, true);
        let asked = w.effects_requests.len();
        action_change_visibility_reset(&w, Some(c));
        let o = w.get(c).unwrap();
        assert!(o.active && o.deactivating);
        assert_eq!(w.effects_requests.len(), asked);
    }

    /// Fixture: a time past the cut's start, in seconds.
    const FIXTURE_LATER: f32 = 1.5;
    /// Fixture: the absolute dot of two offsets of the same turn.
    const FIXTURE_SAME: f32 = 1.0;
    /// Fixture: the absolute dot of two offsets a quarter turn apart.
    const FIXTURE_APART: f32 = 0.5;
    /// Fixture: the cosine of half the limit, 5 degrees, to the precision of a float.
    const FIXTURE_COS_LIMIT: f32 = 0.996_194_7;
    /// Fixture: the tolerance the cosine is compared to.
    const FIXTURE_TOLERANCE: f32 = 1e-6;

    /// A realign with the offset asked for.
    fn asking() -> Realign {
        Realign {
            offset: true,
            ..Default::default()
        }
    }

    /// `RealignOrientation` (0x007D0850): the limit is the cosine of half 10 degrees (0x00C111DC, 0x00AF14C0, 0x00AE70F8); an offset
    /// within it of the one held is not passed, one beyond it is, and +0x15F or +0x160 passes it whatever the dot (0x007D092A,
    /// 0x007D0933); +0x160 records whether it was passed (0x007D099E); no offset asked for (+0x15E clear) is none passed.
    #[test]
    fn realign_orientation_0x007d0850_passes_an_offset_only_outside_the_limit() {
        assert!((realign_cos_limit() - FIXTURE_COS_LIMIT).abs() < FIXTURE_TOLERANCE);
        assert!(
            !Realign::default().realign_orientation(FIXTURE_APART),
            "none asked for, none passed"
        );
        let mut r = asking();
        assert!(!r.realign_orientation(FIXTURE_SAME), "within the limit of the one held");
        assert!(!r.passed);
        assert!(r.realign_orientation(FIXTURE_APART), "beyond it");
        assert!(r.passed);
        assert!(
            r.realign_orientation(FIXTURE_SAME),
            "passed last time: kept without the test (+0x160)"
        );
        let mut skip = Realign {
            skip_test: true,
            ..asking()
        };
        assert!(skip.realign_orientation(FIXTURE_SAME), "+0x15F skips the test");
        assert!(
            !asking().realign_orientation(-FIXTURE_SAME),
            "the dot is taken absolute (0x007D0942)"
        );
    }

    /// `RealignOrientation` (0x007D0850): with the look applied since the step began (+0x162) and no realign (+0x161) the offset is
    /// no longer asked for (0x007D08C0); a realign keeps it. `Step` clears +0x162 (0x007DD4C0).
    #[test]
    fn realign_orientation_0x007d0850_stops_asking_once_applied_without_a_realign() {
        let mut r = Realign {
            applied: true,
            ..asking()
        };
        assert!(!r.realign_orientation(FIXTURE_APART));
        assert!(!r.offset);
        let mut start = Realign {
            applied: true,
            start: true,
            ..asking()
        };
        assert!(start.realign_orientation(FIXTURE_APART));
        r.step();
        assert!(!r.applied);
    }

    /// `RealignOrientation` (0x007D0850): +0x162 with no realign clears +0x15E first (0x007D08C0), so even an offset passed last time
    /// (+0x160) or one whose test is skipped (+0x15F) is not passed, and +0x160 ends clear (0x007D099E).
    #[test]
    fn realign_orientation_0x007d0850_applied_without_a_realign_clears_the_offset_first() {
        let mut r = Realign {
            applied: true,
            passed: true,
            skip_test: true,
            ..asking()
        };
        assert!(!r.realign_orientation(FIXTURE_APART));
        assert!(!r.offset);
        assert!(!r.passed);
    }

    /// `RealignOrientation` (0x007D0850): with the realign (+0x161) set, +0x162 does not clear +0x15E (`TEST CL` at 0x007D08BC); the
    /// offset stays asked for and is passed by the test as usual.
    #[test]
    fn realign_orientation_0x007d0850_a_realign_keeps_the_offset_asked_for() {
        let mut r = Realign {
            applied: true,
            start: true,
            ..asking()
        };
        assert!(
            !r.realign_orientation(FIXTURE_SAME),
            "within the limit: the test still runs"
        );
        assert!(r.offset);
        assert!(r.realign_orientation(FIXTURE_APART));
        assert!(r.offset);
    }

    /// `RealignOrientation` (0x007D0850): with +0x15E clear no offset is asked for (null at 0x007D08FD), whatever the dot and even
    /// with +0x15F or +0x160 set, and +0x160 is cleared (0x007D099E).
    #[test]
    fn realign_orientation_0x007d0850_passes_nothing_when_no_offset_is_asked_for() {
        for dot in [FIXTURE_SAME, FIXTURE_APART, 0.0] {
            let mut r = Realign {
                skip_test: true,
                passed: true,
                ..Realign::default()
            };
            assert!(!r.realign_orientation(dot));
            assert!(!r.passed);
        }
    }

    /// `RealignOrientation` (0x007D0850): with the offset asked for, +0x15F or +0x160 passes it without the test (0x007D092A,
    /// 0x007D0933), even for an offset the same as the one held.
    #[test]
    fn realign_orientation_0x007d0850_skip_or_passed_last_time_skips_the_test() {
        let mut skip = Realign {
            skip_test: true,
            ..asking()
        };
        assert!(skip.realign_orientation(FIXTURE_SAME));
        let mut kept = Realign {
            passed: true,
            ..asking()
        };
        assert!(kept.realign_orientation(FIXTURE_SAME));
    }

    /// `RealignOrientation` (0x007D0850): the offset is dropped only where the limit's cosine is below the dot (`TEST AH,5` and `JP`
    /// at 0x007D0988): a dot equal to the cosine is passed, the next float above it is not, and a NaN dot is passed (unordered).
    #[test]
    fn realign_orientation_0x007d0850_drops_only_an_offset_whose_dot_is_above_the_cosine() {
        let cos = realign_cos_limit();
        assert!(asking().realign_orientation(cos), "at the limit: passed");
        let above = f32::from_bits(cos.to_bits() + 1);
        assert!(!asking().realign_orientation(above), "within the limit: dropped");
        let below = f32::from_bits(cos.to_bits() - 1);
        assert!(asking().realign_orientation(below), "beyond the limit: passed");
        assert!(asking().realign_orientation(f32::NAN), "unordered: passed");
    }

    /// `RealignOrientation` (0x007D0850): the dot is taken absolute (`FABS` at 0x007D0942), so a negated offset of one within the limit
    /// is dropped too, and a negated one beyond it passed.
    #[test]
    fn realign_orientation_0x007d0850_takes_the_dot_absolute() {
        assert!(!asking().realign_orientation(-FIXTURE_SAME));
        assert!(asking().realign_orientation(-FIXTURE_APART));
    }

    /// `RealignOrientation` (0x007D0850): +0x160 is whether the offset was passed (0x007D099E); once set the next call passes without
    /// the test, and a call that drops it clears it.
    #[test]
    fn realign_orientation_0x007d0850_records_whether_it_passed() {
        let mut r = asking();
        assert!(r.realign_orientation(FIXTURE_APART));
        assert!(r.passed);
        assert!(r.realign_orientation(FIXTURE_SAME), "passed last time: no test");
        assert!(r.passed);
        r.applied = true;
        assert!(!r.realign_orientation(FIXTURE_APART));
        assert!(!r.passed);
    }

    /// `UpdateBetweenCategories` (0x007D8610), the crossing of category 20 for a head tracking: the start sets the offset and the
    /// realign (0x007D86E3, 0x007D86E9), a seek also skips the test (0x007D86F8), a `RealignCont` action sets the offset at any
    /// time (0x007D8710), and an actor with no look-at or no head tracking does nothing; `Advance` clears the three first.
    /// `UpdateBetweenCategories` (0x007D8610), the neutral reset (0x007D8664 to 0x007D86B1): an actor with a look-at, no pose and a
    /// previous pose, at the cut's start, has its look-at reset and the three flags set, head tracking or not; a pose of its own, no
    /// previous pose or a later time leave it.
    #[test]
    fn update_between_categories_0x007d8610_resets_to_neutral_from_a_previous_pose() {
        /// Fixture: a pose row.
        const POSE: i32 = 3;
        let posed = |pose, previous_pose| CrossingActor {
            has_look_at: true,
            pose,
            previous_pose,
            ..Default::default()
        };
        let mut r = Realign::default();
        let crossed = r.crossing(0.0, false, posed(None, Some(POSE)));
        assert!(crossed.reset_to_neutral && !crossed.realign);
        assert!(r.offset && r.skip_test && r.start);
        for (pose, previous, time) in [
            (Some(POSE), Some(POSE), 0.0),
            (None, None, 0.0),
            (None, Some(POSE), FIXTURE_LATER),
        ] {
            let mut r = Realign::default();
            assert!(!r.crossing(time, false, posed(pose, previous)).reset_to_neutral);
            assert_eq!(r, Realign::default());
        }
        let no_look_at = CrossingActor {
            has_look_at: false,
            ..posed(None, Some(POSE))
        };
        assert!(!Realign::default().crossing(0.0, false, no_look_at).reset_to_neutral);
    }

    /// `Actor::Reset` (0x007D8920): the look-at is reset to neutral only for an actor that has one and is no conversation participant.
    #[test]
    fn actor_reset_0x007d8920_resets_the_look_at_of_a_non_participant() {
        assert!(resets_look_at_at_cut_end(true, false));
        assert!(!resets_look_at_at_cut_end(true, true));
        assert!(!resets_look_at_at_cut_end(false, false));
    }

    #[test]
    fn update_between_categories_0x007d8610_head_tracking_flags() {
        let actor = |has_look_at, has_headtracking, realign_cont_at| CrossingActor {
            has_look_at,
            has_headtracking,
            realign_cont_at,
            ..Default::default()
        };
        let mut r = Realign::default();
        assert!(!r.crossing(0.0, false, actor(false, true, true)).realign, "no look-at");
        assert!(
            !r.crossing(0.0, false, actor(true, false, true)).realign,
            "no head tracking"
        );
        assert_eq!(r, Realign::default());
        assert!(r.crossing(0.0, false, actor(true, true, false)).realign);
        assert!(r.offset && r.start && !r.skip_test);
        r.advance();
        assert!(!r.offset && !r.start);
        assert!(r.crossing(0.0, true, actor(true, true, false)).realign);
        assert!(r.skip_test);
        r.advance();
        assert!(r.crossing(FIXTURE_LATER, false, actor(true, true, false)).realign);
        assert!(!r.offset && !r.start, "past the start nothing is set");
        assert!(r.crossing(FIXTURE_LATER, false, actor(true, true, true)).realign);
        assert!(r.offset && !r.start, "RealignCont sets the offset alone");
        r.advance();
        r.update();
        assert!(
            r.offset && r.skip_test && r.start,
            "ActionHeadtracking::Update (0x007D0D84, 0x007D0D8E, 0x007D0D98)"
        );
    }

    /// `Actor::Advance` 0x007DA388..0x007DA395: the start must be no later than the time plus the double at 0x00B10B98,
    /// summed as the x87 does: 1.0001 as a float is past 1.0 + 1e-4, though the float sum would let it in.
    #[test]
    fn actor_advance_0x007da1e0_a_start_past_the_time_and_its_margin_is_not_live() {
        assert!(live(1.0, 5.0, 1.0), "a start at the time");
        assert!(live(1.000_09, 5.0, 1.0), "a start inside the margin");
        assert!(!live(1.0001, 5.0, 1.0), "the float 1.0001 is past 1.0 + 1e-4");
        assert!(!live(1.0, 5.0, 0.9999), "the float 0.9999 plus 1e-4 falls short of 1.0");
        assert!(f64::from(1.0001f32) > 1.0 + SEEK_NEAR);
    }

    /// `Actor::Advance` 0x007DA3C2..0x007DA3D5: the stop must be no earlier than the time less the double 1e-4, equality
    /// counting: at the stop and a hair past it the action is live, at the float 1.0001 past a stop of 1 it is not.
    #[test]
    fn actor_advance_0x007da1e0_a_stop_is_live_up_to_the_time_less_its_margin() {
        assert!(live(0.0, 1.0, 1.0), "at the stop");
        assert!(live(0.0, 1.0, 1.000_09), "inside the margin past it");
        assert!(!live(0.0, 1.0, 1.0001), "the float 1.0001 less 1e-4 is past 1.0");
        assert!(!live(0.0, 1.0, 1.01));
        // Equality counts (C3 alone set, the JP at 0x007DA3D5 not taken): at 1e30 the margin is lost in the double's
        // rounding, so the time less it is the stop itself.
        let far = 1e30f32;
        assert_eq!(f64::from(far) - SEEK_NEAR, f64::from(far));
        assert!(live(0.0, far, far), "the time less the margin equal to the stop");
    }

    /// `Actor::Advance` 0x007DA392 and 0x007DA3D5: a NaN anywhere makes both compares unordered, and the action is not live.
    #[test]
    fn actor_advance_0x007da1e0_a_nan_is_not_live() {
        assert!(!live(f32::NAN, 1.0, 0.5));
        assert!(!live(0.0, f32::NAN, 0.5));
        assert!(!live(0.0, 1.0, f32::NAN));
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

    /// `Actor::AddAction` 0x007DEAC0 pushes only what `CreateAction` 0x007DDAA0 made (0x007DEAD6): an actor's list drops each
    /// action of a type the switch has no case for, wherever it stands, and keeps the others in the file's order.
    #[test]
    fn create_action_0x007ddaa0_an_actors_list_keeps_only_made_actions_in_order() {
        let mut list: Vec<(u8, char)> = vec![(4, 'a'), (5, 'x'), (25, 'b'), (0, 'y'), (47, 'c'), (48, 'z'), (13, 'd')];
        keep_created_actions(&mut list, |x| x.0);
        assert_eq!(list, [(4, 'a'), (25, 'b'), (47, 'c'), (13, 'd')]);
        let mut none: Vec<u8> = vec![5, 12, 26];
        keep_created_actions(&mut none, |x| *x);
        assert!(none.is_empty());
    }

    /// An action is live a hair beyond its interval, a clip only from its start to before its end, and a step goes through
    /// every start and stop inside [before, t] once each (`Actor::CollectStepTimes` 0x007D8B00).
    #[test]
    fn intervals_and_steps() {
        assert!(live(1.0, 2.0, 2.00005) && !live(1.0, 2.0, 2.01));
        assert!(covers(1.0, 2.0, 1.0) && !covers(1.0, 2.0, 2.0));
        let times = step_times([(0.0, 1.0), (1.0, 1.0), (0.5, 3.0)], [], &[], 0.0, 1.0);
        assert_eq!(
            times,
            [0.0, 0.5, 1.0],
            "a start on the time before is taken; a start equal to a stop is once; the time itself ends the list"
        );
        assert_eq!(
            step_times([], [], &[], 0.0, 0.2),
            [0.2],
            "a step with nothing in it still lands on its time"
        );
        assert_eq!(step_times([(0.1, 0.5)], [], &[], 0.0, 0.3), [0.1, 0.3]);
        assert_eq!(frame_time(0.02, 30.0), 1.0 / 30.0);
    }

    /// `Actor::CollectStepTimes` (0x007D8B00) and `ActionHeadtracking::WantsSubsteps` (0x007CD310): a seeking step's head
    /// tracking adds the 1/30 s grid.
    #[test]
    fn collect_step_times_0x007d8b00_adds_the_seek_substeps_of_a_head_tracking() {
        // 0x007D8B00's seek substeps: the 1/30 s grid from the rounded `prev` up to below `t`.
        let sub = seek_substeps(0.1, 0.2);
        assert_eq!(sub.len(), 3, "{sub:?}");
        assert!((sub[0] - 0.1).abs() < 1e-6 && (sub[2] - 0.1667).abs() < 1e-3);
        assert!(seek_substeps(f32::NEG_INFINITY, 1.0).is_empty());
        assert!(wants_substeps(false, false) && wants_substeps(true, true));
        assert!(!wants_substeps(true, false), "0x007CD329");
    }

    /// Fixture: the step's time before.
    const PREV: f32 = 1.0;
    /// Fixture: the step's time.
    const TIME: f32 = 2.0;

    /// The step's times over one action's (start, stop), with nothing else.
    fn times_of(start: f32, stop: f32) -> Vec<f32> {
        step_times([(start, stop)], [], &[], PREV, TIME)
    }

    /// 0x007D8B52..0x007D8B99: a start is taken from `prev <= start` (FCOMPP, `TEST AH, 0x41` / `JP`: equality passes) to
    /// `start <= time` (`TEST AH, 0x1` / `JNZ`): both ends included.
    #[test]
    fn collect_step_times_0x007d8b00_takes_a_start_from_prev_to_time_both_included() {
        assert_eq!(times_of(PREV, 9.0), [PREV, TIME], "a start at prev");
        assert_eq!(times_of(1.5, 9.0), [1.5, TIME]);
        assert_eq!(times_of(TIME, 9.0), [TIME], "a start at time, once");
    }

    /// 0x007D8B5F, 0x007D8B99: a start before prev or after time is no step time.
    #[test]
    fn collect_step_times_0x007d8b00_leaves_a_start_outside_the_window() {
        assert_eq!(times_of(0.5, 9.0), [TIME]);
        assert_eq!(times_of(3.0, 9.0), [TIME]);
    }

    /// 0x007D8C3E..0x007D8C83: a stop has the same window, [prev, time].
    #[test]
    fn collect_step_times_0x007d8b00_takes_a_stop_from_prev_to_time_both_included() {
        assert_eq!(times_of(-5.0, PREV), [PREV, TIME], "a stop at prev");
        assert_eq!(times_of(-5.0, 1.5), [1.5, TIME]);
        assert_eq!(times_of(-5.0, TIME), [TIME]);
        assert_eq!(times_of(-5.0, 0.5), [TIME], "before prev");
        assert_eq!(times_of(-5.0, 3.0), [TIME], "after time");
    }

    /// 0x007D8B5F, 0x007D8C4B: an unordered compare sets C0, C2 and C3, so a start or stop that is not a number is skipped.
    #[test]
    fn collect_step_times_0x007d8b00_takes_no_time_that_is_not_a_number() {
        assert_eq!(times_of(f32::NAN, f32::NAN), [TIME]);
        assert_eq!(step_times([], [f32::NAN], &[], PREV, TIME), [TIME]);
    }

    /// `VectorContains` (0x007D3830) before every push: a time already there, from another action, the same action, a pose
    /// end or a substep, is not added again.
    #[test]
    fn collect_step_times_0x007d8b00_adds_each_time_once() {
        assert_eq!(
            step_times([(1.5, 1.5), (1.5, 1.8), (1.2, 1.8)], [1.2], &[1.5, 1.8], PREV, TIME),
            [1.2, 1.5, 1.8, TIME]
        );
    }

    /// 0x007DA138..0x007DA154: each actor's window starts at the time less `Step`'s seconds, so a step by none (the clock's
    /// warm-up, the cut's first) has its time alone: an action that starts and stops before 0 adds nothing to it.
    #[test]
    fn collect_step_times_0x007da0f0_the_window_starts_at_the_time_less_the_steps_seconds() {
        assert_eq!(step_window_start(TIME, TIME - PREV), PREV);
        let mut clock = Clock::new(30.0, 10.0);
        let first = clock.update(0.5);
        let start = step_window_start(clock.t, first.dt);
        assert_eq!(start, 0.0, "the warm-up steps by none");
        assert_eq!(step_times([(-1.0, -0.5)], [], &[], start, clock.t), [0.0]);
        clock.update(0.5);
        let later = clock.update(0.5);
        assert_eq!(
            step_window_start(clock.t, later.dt),
            0.0,
            "a later step starts where the last one ended"
        );
        assert_eq!(step_times([(0.0, 0.2)], [], &[], 0.0, clock.t), [0.0, 0.2, clock.t]);
    }

    /// 0x007DA100..0x007DA15F: every actor adds to one list, in the player's order; a time two actors share is listed once.
    #[test]
    fn collect_step_times_0x007da0f0_pools_every_actors_times_once() {
        let first_actor = [(1.2, 1.6)];
        let second_actor = [(1.6, 1.4)];
        let times = step_times(first_actor.into_iter().chain(second_actor), [], &[], PREV, TIME);
        assert_eq!(times, [1.2, 1.4, 1.6, TIME]);
    }

    /// 0x007DA18B: the gathered times are sorted ascending before the step's own time is considered.
    #[test]
    fn collect_step_times_0x007da0f0_sorts_the_times_ascending() {
        let times = step_times([(1.8, 1.3)], [1.5], &[1.9, 1.1], PREV, TIME);
        assert_eq!(times, [1.1, 1.3, 1.5, 1.8, 1.9, TIME]);
    }

    /// 0x007DA195..0x007DA1A5: with no time from any actor the step's only time is its own.
    #[test]
    fn collect_step_times_0x007da0f0_with_no_times_steps_to_its_time_alone() {
        assert_eq!(step_times([], [], &[], PREV, TIME), [TIME]);
        assert_eq!(times_of(5.0, 6.0), [TIME]);
    }

    /// 0x007DA1B5..0x007DA1CE: the time is added only where the last time plus 1e-4 is below it; within 1e-4 it is not.
    #[test]
    fn collect_step_times_0x007da0f0_adds_its_time_only_past_1e4_above_the_last() {
        assert_eq!(times_of(1.5, 1.5), [1.5, TIME]);
        assert_eq!(times_of(1.99995, 1.99995), [1.99995], "within 1e-4 of the time");
        assert_eq!(times_of(TIME, TIME), [TIME], "the time itself, once");
    }

    /// 0x007DA1B7..0x007DA1C2: the 1e-4 is the double at 0x00B10B98 and the sum is not rounded to a float. 0.9999 plus 1e-4
    /// is below 1 in double, so 1 is added, where the float sum rounds up to 1 and would leave it out.
    #[test]
    fn collect_step_times_0x007da0f0_tests_the_margin_in_double() {
        let last = 0.9999_f32;
        assert!(f64::from(last) + SEEK_NEAR < 1.0);
        assert!(last + 0.0001_f32 >= 1.0, "the float sum would leave the time out");
        assert_eq!(step_times([(last, last)], [], &[], 0.5, 1.0), [last, 1.0]);
    }

    /// 0x007D8CED..0x007D8D48: an actor with a pose and a length above 0 adds its pose's end, its start plus its length, in
    /// the same window as the actions' times, both ends included.
    #[test]
    fn collect_step_times_0x007d8b00_adds_the_pose_end_from_prev_to_time() {
        assert_eq!(follower_pose_end(true, 0.5, 1.0), Some(1.5));
        let with_end =
            |start: f32, length: f32| step_times([], follower_pose_end(true, length, start), &[], PREV, TIME);
        assert_eq!(with_end(1.0, 0.5), [1.5, TIME]);
        assert_eq!(with_end(0.5, 0.5), [PREV, TIME], "an end at prev");
        assert_eq!(with_end(1.5, 0.5), [TIME], "an end at time, once");
    }

    /// 0x007D8CF4, 0x007D8D03, 0x007D8D23, 0x007D8D2F: no pose, a length of 0 or less or not a number, or an end outside
    /// [prev, time], adds no pose end.
    #[test]
    fn collect_step_times_0x007d8b00_adds_no_pose_end_without_a_pose_and_a_length() {
        assert_eq!(follower_pose_end(false, 0.5, 1.0), None);
        assert_eq!(follower_pose_end(true, 0.0, 1.0), None);
        assert_eq!(follower_pose_end(true, -0.5, 1.0), None);
        assert_eq!(follower_pose_end(true, f32::NAN, 1.0), None);
        assert_eq!(
            step_times([], follower_pose_end(true, 0.25, 0.25), &[], PREV, TIME),
            [TIME]
        );
        assert_eq!(
            step_times([], follower_pose_end(true, 2.0, 1.0), &[], PREV, TIME),
            [TIME]
        );
    }

    /// 0x007D8D9A..0x007D8DEA: the grid starts at `trunc(prev * 30 + 0.5) / 30`, the nearest 1/30 s, and steps up by 1/30
    /// while still below prev; each next time is the last plus the float 1/30 (the double at 0x00B231B8).
    #[test]
    fn collect_step_times_0x007d8b00_starts_the_substeps_at_the_grid_on_or_after_prev() {
        let third = |n: f32| ((f64::from(n)) / 30.0) as f32;
        // 0.12 * 30 + 0.5 = 4.1: 4/30, already past prev.
        assert_eq!(seek_substeps(0.12, 0.2)[0], third(4.0));
        // 0.11 * 30 + 0.5 = 3.8: 3/30 is below prev, so it is stepped up once.
        let first = seek_substeps(0.11, 0.2)[0];
        assert!((first - third(4.0)).abs() < 1e-6, "{first}");
        assert!(first >= 0.11);
        // On the grid: prev itself.
        assert_eq!(seek_substeps(third(3.0), 0.2)[0], third(3.0));
        let sub = seek_substeps(0.1, 1.0);
        for pair in sub.windows(2) {
            assert_eq!(pair[1], (f64::from(pair[0]) + f64::from(0.033_333_335_f32)) as f32);
        }
    }

    /// 0x007D8DF0..0x007D8E8A: the substeps run below time, never to it: entered only where the first is below time, and
    /// stepped while the next stays below it.
    #[test]
    fn collect_step_times_0x007d8b00_stops_the_substeps_below_time() {
        let sub = seek_substeps(0.1, 0.2);
        assert!(sub.iter().all(|&t| t < 0.2), "{sub:?}");
        assert!(seek_substeps(0.1, 0.1).is_empty(), "no time below time");
        assert_eq!(seek_substeps(0.0, 0.01), [0.0]);
    }

    /// 0x007D8FC7..0x007D8FDF, 0x007D9008: of the accepted hits the highest gives the height (`best < h` keeps the larger).
    #[test]
    fn trace_ground_height_0x007d8eb0_takes_the_highest_accepted_hit() {
        assert_eq!(
            trace_ground_height(&[(1.0, false), (3.0, false), (2.0, false)]),
            Some(3.0)
        );
        assert_eq!(
            trace_ground_height(&[(-4.0, false)]),
            Some(-4.0),
            "a single hit below zero"
        );
    }

    /// 0x007D8F9F..0x007D8FA7: a hit with the ignore flag (bit 24 of its flags) is skipped, even the highest.
    #[test]
    fn trace_ground_height_0x007d8eb0_skips_an_ignored_hit_even_the_highest() {
        assert_eq!(trace_ground_height(&[(9.0, true), (2.0, false)]), Some(2.0));
        assert_eq!(
            trace_ground_height(&[(2.0, false), (9.0, true), (1.0, false)]),
            Some(2.0)
        );
    }

    /// 0x007D8FFA..0x007D8FFF: with no hit, or only ignored ones, the found byte stays 0: no height.
    #[test]
    fn trace_ground_height_0x007d8eb0_gives_none_without_an_accepted_hit() {
        assert_eq!(trace_ground_height(&[]), None);
        assert_eq!(trace_ground_height(&[(5.0, true), (6.0, true)]), None);
    }

    /// The loop over the hits (0x007D8F86..0x007D8FF8): wherever the highest accepted hit comes, it wins, and hits of
    /// equal height give that height.
    #[test]
    fn trace_ground_height_0x007d8eb0_does_not_depend_on_the_hits_order() {
        let hits = [(1.0, false), (4.0, false), (7.0, true), (2.5, false)];
        for k in 0..hits.len() {
            let mut turned = hits;
            turned.rotate_left(k);
            assert_eq!(trace_ground_height(&turned), Some(4.0), "{turned:?}");
        }
        assert_eq!(trace_ground_height(&[(2.0, false), (2.0, false)]), Some(2.0));
    }

    fn slope_vertex(time: f32, value: f32, transition: u8) -> Vertex {
        Vertex {
            time,
            value,
            transition,
            ..Vertex::default()
        }
    }

    /// A Bezier segment from (times[0], values[0]) to (times[3], values[3]), its controls the middle two of each.
    fn slope_bezier(times: [f32; 4], values: [f32; 4]) -> [Vertex; 2] {
        [
            Vertex {
                control1: [times[1], values[1]],
                control2: [times[2], values[2]],
                ..slope_vertex(times[0], values[0], 0)
            },
            slope_vertex(times[3], values[3], 1),
        ]
    }

    /// `Curve::GetVertexCount` (0x007CF2D0): a curve answers its vertices' number (0x007CF2D7), and `SlopeAt` takes a real
    /// segment once that is two.
    #[test]
    fn get_vertex_count_0x007cf2d0_counts_the_curves_vertices() {
        let v = [slope_vertex(0.0, 0.0, 1), slope_vertex(2.0, 4.0, 1)];
        assert_eq!(slope_at(&v, 1.0), 2.0);
    }

    /// `Curve::GetVertexCount` (0x007CF2D0): a curve with no vertex array (+0x4 null) answers 0 (0x007CF2DA), so `SlopeAt`
    /// answers 0 at any time.
    #[test]
    fn get_vertex_count_0x007cf2d0_of_a_curve_with_no_array_is_zero() {
        for time in [-1.0, 0.0, 5.0] {
            assert_eq!(slope_at(&[], time), 0.0);
        }
    }

    /// `Curve::GetVertexTime` (0x007D02C0): the vertex at an index answers its own time (field 0x14FA of that element,
    /// 0x007D02D7 to 0x007D02FE), so `SlopeAt` finds its segment and its span from the times in list order: with uneven
    /// spans each segment's slope is its own rise over its own span.
    #[test]
    fn get_vertex_time_0x007d02c0_answers_each_vertex_its_own_time() {
        let v = [
            slope_vertex(0.0, 0.0, 1),
            slope_vertex(1.0, 10.0, 1),
            slope_vertex(5.0, 30.0, 1),
            slope_vertex(7.0, 31.0, 1),
        ];
        assert_eq!(slope_at(&v, 0.5), 10.0);
        assert_eq!(slope_at(&v, 3.0), 5.0);
        assert_eq!(slope_at(&v, 6.0), 0.5);
        // The ends are the first and the last vertex's times: a time outside them is put at them.
        assert_eq!(slope_at(&v, -3.0), 10.0);
        assert_eq!(slope_at(&v, 9.0), 0.5);
    }

    /// `Curve::GetVertexTime` (0x007D02C0): a vertex with no time field answers 0.0 (`FLDZ` at 0x007D02C7, returned by
    /// `ReadFloat` 0x004EBF70 at 0x004EBFAA), so `SlopeAt` takes it as a vertex at time 0.
    #[test]
    fn get_vertex_time_0x007d02c0_of_a_vertex_with_no_time_is_zero() {
        let unset = Vertex {
            value: 2.0,
            transition: 1,
            ..Default::default()
        };
        assert_eq!(unset.time, 0.0);
        let v = [unset, slope_vertex(4.0, 10.0, 1)];
        // The span runs from 0 to 4: a rise of 8 over it, and a time before 0 is put at the first vertex.
        assert_eq!(slope_at(&v, 2.0), 2.0);
        assert_eq!(slope_at(&v, -1.0), 2.0);
        // As the later vertex it ends a span running backwards from 4 to 0, which has no slope.
        let v = [slope_vertex(4.0, 10.0, 1), unset];
        assert_eq!(slope_at(&v, 2.0), 0.0);
    }

    /// `Curve::GetVertexValue` (0x007D0310): the vertex at an index answers its own value (field 0x14FB of that element,
    /// 0x007D031E to 0x007D034E), not its time and not a neighbour's, so `SlopeAt` takes each segment's rise from the
    /// values of the two vertices that bound it.
    #[test]
    fn get_vertex_value_0x007d0310_answers_each_vertex_its_own_value() {
        let v = [
            slope_vertex(0.0, 3.0, 1),
            slope_vertex(1.0, 13.0, 1),
            slope_vertex(2.0, 7.0, 1),
            slope_vertex(3.0, 8.0, 1),
        ];
        assert_eq!(slope_at(&v, 0.5), 10.0);
        assert_eq!(slope_at(&v, 1.5), -6.0);
        assert_eq!(slope_at(&v, 2.5), 1.0);
        // The same times with other values give other slopes: the rise is the values', not the times'.
        let flat: Vec<Vertex> = v.iter().map(|x| slope_vertex(x.time, 4.0, 1)).collect();
        for time in [0.5, 1.5, 2.5] {
            assert_eq!(slope_at(&flat, time), 0.0);
        }
    }

    /// `Curve::GetVertexValue` (0x007D0310): a Bezier segment's value curve ends on its two vertices' values, with the
    /// controls between them (`SlopeAt` 0x007D2760): moving the later vertex's value alone changes the slope.
    #[test]
    fn get_vertex_value_0x007d0310_ends_a_bezier_segments_value_curve() {
        // Half way (s = 0.5) dV/ds is 0.75 * (v3 + v2 - v1 - v0), over a span of 3.
        let v = slope_bezier([0.0, 1.0, 2.0, 3.0], [0.0, 2.0, 4.0, 6.0]);
        assert_eq!(slope_at(&v, 1.5), 2.0);
        let v = slope_bezier([0.0, 1.0, 2.0, 3.0], [0.0, 2.0, 4.0, 12.0]);
        assert_eq!(slope_at(&v, 1.5), 3.5);
        let v = slope_bezier([0.0, 1.0, 2.0, 3.0], [-8.0, 2.0, 4.0, 6.0]);
        assert_eq!(slope_at(&v, 1.5), 4.0);
    }

    /// `Curve::GetVertexValue` (0x007D0310): a vertex with no value field answers 0.0 (`FLDZ` at 0x007D0317, returned by
    /// `ReadFloat` 0x004EBF70 at 0x004EBFAE), so `SlopeAt` takes it as a vertex of value 0.
    #[test]
    fn get_vertex_value_0x007d0310_of_a_vertex_with_no_value_is_zero() {
        let unset = |time: f32| Vertex {
            time,
            transition: 1,
            ..Default::default()
        };
        assert_eq!(unset(0.0).value, 0.0);
        // The rise runs from 0 up to 10 over a span of 4.
        let v = [unset(0.0), slope_vertex(4.0, 10.0, 1)];
        assert_eq!(slope_at(&v, 2.0), 2.5);
        // As the later vertex it ends a fall from 8 to 0.
        let v = [slope_vertex(0.0, 8.0, 1), unset(4.0)];
        assert_eq!(slope_at(&v, 2.0), -2.0);
    }

    #[test]
    fn slope_at_is_zero_under_two_vertices() {
        assert_eq!(slope_at(&[], 1.0), 0.0);
        assert_eq!(slope_at(&[slope_vertex(0.0, 5.0, 1)], 0.0), 0.0);
    }

    #[test]
    fn slope_at_takes_a_time_outside_the_span_at_its_end_vertex() {
        let v = [
            slope_vertex(1.0, 0.0, 1),
            slope_vertex(2.0, 2.0, 1),
            slope_vertex(3.0, 8.0, 1),
        ];
        // Before the first vertex: the first segment's slope, not 0; after the last: the last segment's.
        assert_eq!(slope_at(&v, -10.0), 2.0);
        assert_eq!(slope_at(&v, 1.0), 2.0);
        assert_eq!(slope_at(&v, 10.0), 6.0);
        assert_eq!(slope_at(&v, 3.0), 6.0);
    }

    #[test]
    fn slope_at_takes_the_segment_ending_at_a_vertex_time() {
        let v = [
            slope_vertex(0.0, 0.0, 1),
            slope_vertex(1.0, 1.0, 1),
            slope_vertex(2.0, 4.0, 1),
        ];
        assert_eq!(slope_at(&v, 0.5), 1.0);
        // At the middle vertex's own time the segment ending there, not the one starting there.
        assert_eq!(slope_at(&v, 1.0), 1.0);
        assert_eq!(slope_at(&v, 1.5), 3.0);
    }

    #[test]
    fn slope_at_uses_the_first_segment_where_no_vertex_is_found() {
        // A NaN time passes both end tests and is not before any vertex: the index stays 0.
        let v = [
            slope_vertex(0.0, 0.0, 1),
            slope_vertex(1.0, 3.0, 1),
            slope_vertex(2.0, 13.0, 1),
        ];
        assert_eq!(slope_at(&v, f32::NAN), 3.0);
    }

    #[test]
    fn slope_at_is_zero_for_a_segment_no_longer_than_the_minimum_span() {
        let short = [slope_vertex(0.0, 0.0, 1), slope_vertex(SLOPE_MIN_SPAN, 1.0, 1)];
        assert_eq!(slope_at(&short, 0.0), 0.0);
        let long = [slope_vertex(0.0, 0.0, 1), slope_vertex(2.0 * SLOPE_MIN_SPAN, 1.0, 1)];
        assert!(slope_at(&long, 0.0) > 0.0);
        // Times running backwards: the time is put at the first vertex's, the first segment's span is negative.
        let backwards = [
            slope_vertex(5.0, 0.0, 1),
            slope_vertex(1.0, 1.0, 1),
            slope_vertex(2.0, 2.0, 1),
        ];
        assert_eq!(slope_at(&backwards, 0.0), 0.0);
    }

    #[test]
    fn slope_at_of_a_linear_segment_is_its_rise_over_its_span() {
        let v = [slope_vertex(1.0, 2.0, 1), slope_vertex(5.0, 10.0, 1)];
        for t in [1.0, 2.0, 4.5, 5.0] {
            assert_eq!(slope_at(&v, t), 2.0, "at {t}");
        }
    }

    #[test]
    fn slope_at_of_a_step_or_unknown_transition_is_zero() {
        for transition in [2, 3, 255] {
            let v = [slope_vertex(0.0, 0.0, transition), slope_vertex(1.0, 5.0, 1)];
            assert_eq!(slope_at(&v, 0.5), 0.0, "transition {transition}");
        }
    }

    #[test]
    fn slope_at_of_a_bezier_is_dv_ds_at_the_solved_parameter_over_the_span() {
        // Time controls at thirds: x(s) = 3s, so the time 1.5 is s = 0.5; values s³ give dV/ds = 3s² = 0.75, over 3.
        let cubic = slope_bezier([0.0, 1.0, 2.0, 3.0], [0.0, 0.0, 0.0, 1.0]);
        assert!((slope_at(&cubic, 1.5) - 0.25).abs() < 1e-6);
        // Time curve s³ (span 1): the time 0.125 is s = 0.5; values at thirds give dV/ds = 1. The slope is that over the
        // span, 1, not over dT/ds (0.75), which would be 4/3.
        let eased = slope_bezier([0.0, 0.0, 0.0, 1.0], [0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0]);
        assert!((slope_at(&eased, 0.125) - 1.0).abs() < 1e-5);
    }

    /// The parameter Bezier::SolveParameter (0x007CCDF0) found for a segment with these times at `time`, read back through
    /// `slope_at`: with the values 0, 0, 0, 1 the slope is 3s² over the span.
    fn solved_parameter(times: [f32; 4], time: f32) -> f32 {
        let span = times[3] - times[0];
        let slope = slope_at(&slope_bezier(times, [0.0, 0.0, 0.0, 1.0]), time);
        (slope * span / 3.0).sqrt()
    }

    /// Bezier::SolveParameter 0x007CCDF0: the parameter is where the time curve u³T0 + 3u²s·C1 + 3us²·C2 + s³T1 reaches the time,
    /// within the tolerance; only the times move it, the values do not.
    #[test]
    fn solve_parameter_finds_where_the_time_curve_reaches_the_time() {
        // Time curve s³: the time 0.3 is reached at s = 0.3^(1/3).
        let times = [0.0, 0.0, 0.0, 1.0];
        let s = solved_parameter(times, 0.3);
        assert!((s * s * s - 0.3).abs() <= 2.0 * SOLVE_PARAMETER_TOLERANCE, "s = {s}");
        // Doubling the end value doubles the slope exactly: the same s: the search (0x007CCDF0) loads only the time fields +0, +8, +0x10 and +0x18.
        let one = slope_at(&slope_bezier(times, [0.0, 0.0, 0.0, 1.0]), 0.3);
        let two = slope_at(&slope_bezier(times, [0.0, 0.0, 0.0, 2.0]), 0.3);
        assert_eq!(two, 2.0 * one);
        // The control times do move it: time controls at thirds (x = s) put the time 0.3 at s = 0.3.
        let even = solved_parameter([0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0], 0.3);
        assert!((even - 0.3).abs() < 1e-4, "s = {even}");
    }

    /// 0x007CCE12-0x007CCE23: the first parameter tried is the midpoint of [0, 1]; a time the curve has there is answered 0.5.
    #[test]
    fn solve_parameter_tries_the_midpoint_first() {
        // Time controls at thirds of a span of 3: x(s) = 3s, x(0.5) = 1.5.
        let v = slope_bezier([0.0, 1.0, 2.0, 3.0], [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(slope_at(&v, 1.5), 3.0 * 0.25 / 3.0);
    }

    /// 0x007CCEA8 `FCOMP` with the float at 0x00B23124, `TEST AH,0x41` / `JNP`: the search stops at an offset at or below
    /// SOLVE_PARAMETER_TOLERANCE, the tolerance itself included, and goes on past it.
    #[test]
    fn solve_parameter_stops_at_an_offset_no_more_than_the_tolerance() {
        // Times -1, -1, 1, 1: x(0.5) = 0 exactly. The time -tolerance is off by the tolerance exactly at 0.5.
        let times = [-1.0, -1.0, 1.0, 1.0];
        let v = slope_bezier(times, [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(slope_at(&v, -SOLVE_PARAMETER_TOLERANCE), 3.0 * 0.25 / 2.0);
        // Twice the tolerance off at 0.5: the search moves on, to a parameter below 0.5.
        let s = solved_parameter(times, -2.0 * SOLVE_PARAMETER_TOLERANCE);
        assert!(s < 0.5, "s = {s}");
    }

    /// 0x007CCEB5-0x007CCECE: a curve past the time moves the upper end to the midpoint, one short of it the lower end.
    #[test]
    fn solve_parameter_lowers_the_upper_end_where_the_curve_is_past_the_time() {
        // x(s) = 3s over a span of 3: x(0.5) = 1.5 is past 0.75, so the next try is 0.25, exact; short of 2.25, so 0.75.
        let v = slope_bezier([0.0, 1.0, 2.0, 3.0], [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(slope_at(&v, 0.75), 3.0 * 0.0625 / 3.0);
        assert_eq!(slope_at(&v, 2.25), 3.0 * 0.5625 / 3.0);
    }

    /// Bezier::DerivativeAt 0x007CCF90 calls SolveParameter (0x007CCF9E) and differentiates at its s, not at the time: on the
    /// time curve s³ the time 0.125 is s = 0.5, where values s³ have dV/ds = 0.75 (at s = 0.125 it would be 0.046875).
    #[test]
    fn derivative_at_differentiates_at_the_solved_parameter_not_the_time() {
        let v = slope_bezier([0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(slope_at(&v, 0.125), 0.75);
    }

    /// 0x007CCFAE-0x007CCFFD: dV/ds = V0(-3 + 6s - 3s²) + C1v(3 - 12s + 9s²) + C2v(6s - 9s²) + V1·3s², each value with its own
    /// weight. At s = 0.25 (x = 3s, the time 0.75) the weights are -1.6875, 0.5625, 0.9375, 0.1875, over the span 3.
    #[test]
    fn derivative_at_weighs_each_value_by_its_own_basis_derivative() {
        let times = [0.0, 1.0, 2.0, 3.0];
        let weights = [-1.6875, 0.5625, 0.9375, 0.1875];
        for (k, weight) in weights.into_iter().enumerate() {
            let mut values = [0.0; 4];
            values[k] = 1.0;
            let slope = slope_at(&slope_bezier(times, values), 0.75);
            assert!((slope - weight / 3.0).abs() < 1e-6, "value {k}: {slope}");
        }
    }

    /// Only the four values (+4, +0xC, +0x14, +0x1C) enter the sum, and the weights add to 0: equal values have no slope, whatever
    /// the times or the time asked for.
    #[test]
    fn derivative_at_of_equal_values_is_zero() {
        for times in [[0.0, 1.0, 2.0, 3.0], [0.0, 0.0, 0.0, 1.0], [0.0, 0.9, 1.0, 2.0]] {
            let v = slope_bezier(times, [2.0; 4]);
            for t in [0.1, 0.5, 0.75, 0.9] {
                assert!(slope_at(&v, t).abs() < 1e-5, "times {times:?} at {t}");
            }
        }
    }

    /// At s = 0 dV/ds is 3(C1v - V0), at s = 1 3(V1 - C2v). The ends are reached to within the search's last halvings: x = 3s
    /// over a span of 3, at its start and end times.
    #[test]
    fn derivative_at_is_the_end_tangents_at_the_segments_ends() {
        let v = slope_bezier([0.0, 1.0, 2.0, 3.0], [1.0, 2.0, 5.0, 9.0]);
        assert!((slope_at(&v, 0.0) - 3.0 * (2.0 - 1.0) / 3.0).abs() < 1e-3);
        assert!((slope_at(&v, 3.0) - 3.0 * (9.0 - 5.0) / 3.0).abs() < 1e-3);
    }

    /// `CMP DL, 0x14` / `JC` at 0x007CCED0: at most SOLVE_PARAMETER_STEPS midpoints. A time never within the tolerance of one
    /// answers the 20th: 1 - 2^-20 toward the end, 2^-20 toward the start, not the end itself.
    #[test]
    fn solve_parameter_answers_the_last_of_twenty_midpoints() {
        // A span of 2^20 with time controls at a quarter and three quarters: no midpoint is within the tolerance of either end.
        let span = (1u32 << SOLVE_PARAMETER_STEPS) as f32;
        let v = slope_bezier([0.0, span / 4.0, 3.0 * span / 4.0, span], [0.0, 0.0, 0.0, 1.0]);
        let last = 1.0 - 1.0 / span;
        assert_eq!(slope_at(&v, span), 3.0 * last * last / span);
        let first = 1.0 / span;
        assert_eq!(slope_at(&v, 0.0), 3.0 * first * first / span);
        // A NaN time is not past the curve: it raises the lower end each step, to the same parameter as the end.
        assert_eq!(slope_at(&v, f32::NAN), 3.0 * last * last / span);
    }

    /// Clips that blend share the actor's turn by their weights, and a lone one applies whole (ApplyBlendGads 0x007D8240); a
    /// direct extended entry turns the actor at once and leaves the blend list empty.
    #[test]
    fn blended_clips_share_the_move_by_weight() {
        let at = |x: f32| {
            Some(Placed {
                position: Vec3::new(x, 0.0, 0.0),
                orientation: Quat::IDENTITY,
            })
        };
        let mut placed = at(0.0);
        let mut blend = vec![
            (1.0, Vec3::new(4.0, 0.0, 0.0), Quat::IDENTITY),
            (3.0, Vec3::new(4.0, 0.0, 0.0), Quat::IDENTITY),
        ];
        cross_twenty(&mut placed, Quat::IDENTITY, &[], &mut blend);
        assert!(
            (placed.unwrap().position.x - 4.0).abs() < 1e-5,
            "the shares add to one whole move"
        );
        assert!(blend.is_empty());
        let mut placed = at(0.0);
        let mut blend = vec![(0.0, Vec3::new(9.0, 0.0, 0.0), Quat::IDENTITY)];
        cross_twenty(&mut placed, Quat::IDENTITY, &[], &mut blend);
        assert_eq!(
            placed.unwrap().position,
            Vec3::ZERO,
            "a weight of nothing moves nothing"
        );
        let direct = Extended {
            position: Vec3::new(1.0, 0.0, 0.0),
            orientation: Quat::IDENTITY,
            weight: None,
            future: true,
        };
        let mut placed = at(0.0);
        cross_twenty(&mut placed, Quat::IDENTITY, &[direct], &mut Vec::new());
        assert_eq!(placed.unwrap().position, Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(get_extended_gad_orientation(&[direct]), Quat::IDENTITY);
    }

    /// Fixture: an extended entry of `position`, `orientation` and `weight` (none for a direct one).
    fn extended(position: Vec3, orientation: Quat, weight: Option<f32>) -> Extended {
        Extended {
            position,
            orientation,
            weight,
            future: false,
        }
    }

    /// 0x007D8583..0x007D859C: a direct entry's stored position is added to the actor's stage-local place and set back by
    /// SetStagePlace, so the world place gains it turned by the stage; the crossing answers that the actor moved.
    #[test]
    fn apply_extended_gads_0x007d84a0_a_direct_entry_moves_the_actor_in_the_stages_frame() {
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let mut placed = Some(standing_at());
        let entry = extended(Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY, None);
        assert!(cross_twenty(&mut placed, quarter, &[entry], &mut Vec::new()));
        let p = placed.map(|p| p.position);
        // (1, 0, 0) turned a quarter about z is (0, 1, 0): from (10, -2, 1) to (10, -1, 1).
        assert!(p.is_some_and(|p| near(p, Vec3::new(10.0, -1.0, 1.0))), "{p:?}");
    }

    /// 0x007D85A1..0x007D85C4: a direct entry multiplies onto the stage-local turn, the entry first, set back through
    /// SetStageLocalOrientation: the world turn becomes `stage x entry x conj(stage) x current`, not `entry x current`.
    #[test]
    fn apply_extended_gads_0x007d84a0_a_direct_entry_turns_the_actor_in_the_stages_frame() {
        let quarter = std::f32::consts::FRAC_PI_2;
        let stage = Quat::from_rotation_x(quarter);
        let turn = Quat::from_rotation_z(quarter);
        let current = standing_at().orientation;
        let mut placed = Some(standing_at());
        let entry = extended(Vec3::ZERO, turn, None);
        cross_twenty(&mut placed, stage, &[entry], &mut Vec::new());
        let o = placed.map(|p| p.orientation);
        let expected = stage * turn * stage.conjugate() * current;
        assert!(o.is_some_and(|o| near_turn(o, expected)), "{o:?}");
        assert!(
            !near_turn(expected, turn * current),
            "a turned stage changes the answer"
        );
        // Under the stage, a quarter about the stage's z is a quarter about the world's -y: +x goes to +z.
        let world = stage * turn * stage.conjugate();
        assert!(near(world.rotate(Vec3::X), Vec3::Z), "{:?}", world.rotate(Vec3::X));
    }

    /// FCOMP at 0x007D8559, TEST AH, 0x41 at 0x007D8560: an entry with a weight of 0 or more goes to AddBlendGad (0x007D85F4)
    /// instead of moving the actor directly; a lone weight of 0 is then below the blend's minimum and moves nothing, and a
    /// weight of 0 beside a live record takes no share of the move.
    #[test]
    fn apply_extended_gads_0x007d84a0_a_weight_of_zero_or_more_goes_on_the_blend_list() {
        let entry = extended(Vec3::new(5.0, 0.0, 0.0), Quat::from_rotation_z(1.0), Some(0.0));
        let mut placed = Some(standing_at());
        let mut blend = Vec::new();
        assert!(!cross_twenty(&mut placed, Quat::IDENTITY, &[entry], &mut blend));
        let p = placed.unwrap();
        assert_eq!(p.position, standing_at().position);
        assert_eq!(p.orientation, standing_at().orientation);
        assert!(blend.is_empty(), "the crossing clears the list");
        let mut placed = Some(standing_at());
        let mut blend = vec![(2.0, Vec3::new(0.0, 3.0, 0.0), Quat::IDENTITY)];
        assert!(cross_twenty(&mut placed, Quat::IDENTITY, &[entry], &mut blend));
        let p = placed.map(|p| p.position);
        assert!(p.is_some_and(|p| near(p, Vec3::new(10.0, 1.0, 1.0))), "{p:?}");
    }

    /// FCOMP at 0x007D8559 with a NaN weight is unordered (C0 and C3 both set), so the JNZ at 0x007D8563 is taken: the entry
    /// goes to AddBlendGad, never down the direct path, so the actor does not gain the entry's position as stored.
    #[test]
    fn apply_extended_gads_0x007d84a0_a_nan_weight_is_not_applied_directly() {
        let travel = Vec3::new(5.0, 0.0, 0.0);
        let entry = extended(travel, Quat::IDENTITY, Some(f32::NAN));
        let mut placed = Some(standing_at());
        let mut blend = Vec::new();
        cross_twenty(&mut placed, Quat::IDENTITY, &[entry], &mut blend);
        let p = placed.unwrap().position;
        assert!(!near(p, standing_at().position + travel), "{p:?}");
        assert!(blend.is_empty(), "the crossing clears the list");
    }

    /// 0x007D85C9: the direct entries are applied from the list's start to its end, each from where the one before left the
    /// actor, so the second turn multiplies onto the first: `second x first x current` under an unturned stage.
    #[test]
    fn apply_extended_gads_0x007d84a0_direct_entries_apply_in_the_order_they_were_made() {
        let quarter = std::f32::consts::FRAC_PI_2;
        let (about_z, about_x) = (Quat::from_rotation_z(quarter), Quat::from_rotation_x(quarter));
        let first = extended(Vec3::new(1.0, 0.0, 0.0), about_z, None);
        let second = extended(Vec3::new(0.0, 0.0, 2.0), about_x, None);
        let mut placed = Some(Placed {
            position: Vec3::ZERO,
            orientation: Quat::IDENTITY,
        });
        cross_twenty(&mut placed, Quat::IDENTITY, &[first, second], &mut Vec::new());
        let p = placed.unwrap();
        assert!(near(p.position, Vec3::new(1.0, 0.0, 2.0)), "{:?}", p.position);
        assert!(near_turn(p.orientation, about_x * about_z), "{:?}", p.orientation);
        // +x: a quarter about z takes it to +y, then a quarter about x to +z (the other order would leave +y).
        assert!(
            near(p.orientation.rotate(Vec3::X), Vec3::Z),
            "{:?}",
            p.orientation.rotate(Vec3::X)
        );
    }

    /// 0x007D84B7..0x007D84D5 and 0x007D854F: an empty extended list (and an empty blend list) leaves the actor as it stands.
    #[test]
    fn apply_extended_gads_0x007d84a0_an_empty_list_leaves_the_actor() {
        let mut placed = Some(standing_at());
        assert!(!cross_twenty(
            &mut placed,
            Quat::from_rotation_z(1.0),
            &[],
            &mut Vec::new()
        ));
        let p = placed.unwrap();
        assert_eq!(p.position, standing_at().position);
        assert_eq!(p.orientation, standing_at().orientation);
    }

    /// The conversation camera's incoming offset fades out over the cut's first three seconds.
    #[test]
    fn the_incoming_offset_fades_over_three_seconds() {
        assert_eq!(faded_offset(Vec3::new(3.0, 0.0, 0.0), 0.0), Vec3::new(3.0, 0.0, 0.0));
        assert_eq!(faded_offset(Vec3::new(3.0, 0.0, 0.0), 1.5), Vec3::new(1.5, 0.0, 0.0));
        assert_eq!(faded_offset(Vec3::new(3.0, 0.0, 0.0), 3.1), Vec3::ZERO);
    }

    /// A line with no cut sets the box from the speaker and the camera partner, a metre wider in x and y; a line's cut sets it from
    /// the stage (a stage that answers none leaves the box as it was) (ShowLine 0x0068E250, GetStageBounds 0x007D2CA0).
    #[test]
    fn the_box_comes_from_the_speaker_and_partner_or_the_stage() {
        let mut keep = KeepOut::default();
        keep.around(Vec3::new(5.0, 1.0, 9.0), Vec3::new(3.0, 4.0, 0.0));
        assert_eq!((keep.min, keep.max), (Vec2::new(2.0, 0.0), Vec2::new(6.0, 5.0)));
        keep.from_stage(None);
        assert_eq!((keep.min, keep.max), (Vec2::new(2.0, 0.0), Vec2::new(6.0, 5.0)));
        keep.from_stage(stage_bounds(
            &[Vec3::new(0.0, 0.0, 0.0), Vec3::new(4.0, 2.0, 1.0)],
            Vec3::new(10.0, 0.0, 0.0),
            Quat::IDENTITY,
        ));
        assert_eq!((keep.min, keep.max), (Vec2::new(9.0, -1.0), Vec2::new(15.0, 3.0)));
        assert!(
            keep.is_point_in_bounds(Vec2::new(12.0, 1.0)) && !keep.is_point_in_bounds(Vec2::new(15.0, 1.0)),
            "strictly inside"
        );
    }

    /// The box 0..10 in x and y that the KeepWalkerOutOfConversation (0x007A3B90) tests below walk toward, with nobody kept.
    fn ten_box() -> KeepOut {
        KeepOut {
            min: Vec2::new(0.0, 0.0),
            max: Vec2::new(10.0, 10.0),
            kept: Default::default(),
        }
    }

    /// ActionHeadtracking::WantsSubsteps 0x007CD310: +0x118 clear takes JZ at 0x007CD320 to the 1, whatever +0x11E holds.
    #[test]
    fn wants_substeps_with_the_118_byte_clear() {
        assert!(wants_substeps(false, false));
        assert!(wants_substeps(false, true));
    }

    /// ActionHeadtracking::WantsSubsteps 0x007CD310: +0x118 and +0x11E both set take JNZ at 0x007CD329 to the 1.
    #[test]
    fn wants_substeps_with_both_bytes_set() {
        assert!(wants_substeps(true, true));
    }

    /// ActionHeadtracking::WantsSubsteps 0x007CD310: +0x118 set and +0x11E clear fall to the 0 at 0x007CD32B.
    #[test]
    fn wants_no_substeps_with_118_set_and_11e_clear() {
        assert!(!wants_substeps(true, false));
    }

    /// With the bytes as the player's constructor writes them (0 at 0x007E2844 and 0x007E285E), a head tracking wants
    /// substeps, so a seeking step gets the 1/30 s grid (Actor::CollectStepTimes 0x007D8D8D) from the rounded start to below t.
    #[test]
    fn a_head_tracking_with_the_constructed_bytes_adds_the_seek_grid() {
        assert!(wants_substeps(false, false));
        let grid = seek_substeps(0.1, 0.2);
        assert_eq!(grid.len(), 3, "{grid:?}");
        assert!(grid.iter().all(|&s| (0.09..0.2).contains(&s)), "{grid:?}");
    }

    /// CutscenePlayer::Skip 0x007CD0F0 clears bit 1 of +0x99 (AND 0xFD at 0x007CD0F3) whatever the times are.
    #[test]
    fn skip_always_clears_flag_bit_1() {
        for (start, now) in [(0.0, 1.0), (1.0, 1.0), (2.0, 1.0), (f32::NAN, 1.0)] {
            assert!(skip(start, now).clear_flag_bit_1, "{start} {now}");
        }
    }

    /// CutscenePlayer::Skip 0x007CD0F0 writes the ending state (7) at 0x007CD0FD whatever the times are.
    #[test]
    fn skip_always_sets_the_ending_state() {
        for (start, now) in [(0.0, 1.0), (1.0, 1.0), (2.0, 1.0), (1.0, f32::NAN)] {
            assert_eq!(skip(start, now).state, STATE_ENDING, "{start} {now}");
        }
    }

    /// CutscenePlayer::Skip 0x007CD0F0: a start before the time sets C0 alone, odd parity, so the skipped flag is set.
    #[test]
    fn skip_marks_skipped_when_the_start_is_before_the_time() {
        assert!(skip(0.0, 1.0).set_skipped);
        assert!(skip(-3.0, 0.0).set_skipped);
    }

    /// CutscenePlayer::Skip 0x007CD0F0: a start equal to the time sets C3 alone, odd parity, so the skipped flag is set.
    #[test]
    fn skip_marks_skipped_when_the_start_is_the_time() {
        assert!(skip(1.0, 1.0).set_skipped);
        assert!(skip(0.0, 0.0).set_skipped);
    }

    /// CutscenePlayer::Skip 0x007CD0F0: a start after the time sets neither bit, so JP at 0x007CD10E jumps past the flag.
    #[test]
    fn skip_leaves_skipped_when_the_start_is_after_the_time() {
        assert!(!skip(2.0, 1.0).set_skipped);
        assert!(!skip(0.001, 0.0).set_skipped);
    }

    /// CutscenePlayer::Skip 0x007CD0F0: an unordered compare sets C0 and C3, even parity, so a NaN time leaves the flag.
    #[test]
    fn skip_leaves_skipped_when_a_time_is_nan() {
        assert!(!skip(f32::NAN, 1.0).set_skipped);
        assert!(!skip(1.0, f32::NAN).set_skipped);
        assert!(!skip(f32::NAN, f32::NAN).set_skipped);
    }

    /// CutscenePlayer::Skip 0x007CD0F0 only ever stores 1 at +0x119 (0x007CD110): the untaken path writes nothing, so the whole
    /// effect of a skip past the time is the flag bit and the state, with no skipped flag to write.
    #[test]
    fn skip_never_clears_the_skipped_flag() {
        assert_eq!(
            skip(2.0, 1.0),
            SkipEffect {
                clear_flag_bit_1: true,
                state: STATE_ENDING,
                set_skipped: false,
            }
        );
        assert_eq!(
            skip(1.0, 2.0),
            SkipEffect {
                clear_flag_bit_1: true,
                state: STATE_ENDING,
                set_skipped: true,
            }
        );
    }

    /// IsPointInBounds 0x0068CCF0 returns 1 at 0x0068CD3A when the point is strictly inside on both axes.
    #[test]
    fn is_point_in_bounds_holds_a_point_strictly_inside() {
        let keep = ten_box();
        assert!(keep.is_point_in_bounds(Vec2::new(5.0, 5.0)));
        assert!(keep.is_point_in_bounds(Vec2::new(0.001, 9.999)));
    }

    /// IsPointInBounds 0x0068CCF0 (0x0068CD03, 0x0068CD14): x at or past either x edge is outside, whatever y is.
    #[test]
    fn is_point_in_bounds_rejects_x_outside_whatever_y() {
        let keep = ten_box();
        for x in [-1.0, 0.0, 10.0, 11.0] {
            assert!(!keep.is_point_in_bounds(Vec2::new(x, 5.0)), "x {x}");
        }
    }

    /// IsPointInBounds 0x0068CCF0 (0x0068CD26, 0x0068CD38): y at or past either y edge is outside, whatever x is.
    #[test]
    fn is_point_in_bounds_rejects_y_outside_whatever_x() {
        let keep = ten_box();
        for y in [-1.0, 0.0, 10.0, 11.0] {
            assert!(!keep.is_point_in_bounds(Vec2::new(5.0, y)), "y {y}");
        }
    }

    /// IsPointInBounds 0x0068CCF0: `TEST AH,0x41` takes C3 (equal) as a miss, so every edge and corner is outside.
    #[test]
    fn is_point_in_bounds_counts_every_edge_as_outside() {
        let keep = ten_box();
        for p in [
            Vec2::new(0.0, 5.0),
            Vec2::new(10.0, 5.0),
            Vec2::new(5.0, 0.0),
            Vec2::new(5.0, 10.0),
            Vec2::new(0.0, 0.0),
            Vec2::new(10.0, 10.0),
        ] {
            assert!(!keep.is_point_in_bounds(p), "{p:?}");
        }
    }

    /// IsPointInBounds 0x0068CCF0: an unordered FCOMPP sets C0|C3, so a NaN coordinate jumps to the 0 at 0x0068CD42.
    #[test]
    fn is_point_in_bounds_rejects_nan() {
        let keep = ten_box();
        assert!(!keep.is_point_in_bounds(Vec2::new(f32::NAN, 5.0)));
        assert!(!keep.is_point_in_bounds(Vec2::new(5.0, f32::NAN)));
    }

    /// IsPointInBounds 0x0068CCF0: a box empty or inverted on an axis holds no point.
    #[test]
    fn is_point_in_bounds_holds_nothing_in_an_empty_or_inverted_box() {
        let empty = KeepOut::default();
        assert!(!empty.is_point_in_bounds(Vec2::ZERO));
        let inverted = KeepOut {
            min: Vec2::new(10.0, 0.0),
            max: Vec2::new(0.0, 10.0),
            kept: Default::default(),
        };
        assert!(!inverted.is_point_in_bounds(Vec2::new(5.0, 5.0)));
    }

    /// KeepWalkerOutOfConversation 0x007A3B90 returns at 0x007A3BB0 outside game mode 4: a walker that would be held in the
    /// dialogue mode is neither held nor kept.
    #[test]
    fn keep_walker_out_of_conversation_does_nothing_outside_the_dialogue_mode() {
        let mut keep = ten_box();
        let toward = Vec2::new(1.0, 0.0);
        assert!(!keep.keep_walker_out_of_conversation(false, Some(0), 1, Vec2::new(-1.0, 5.0), toward, 1.0));
        assert!(keep.kept.is_empty());
    }

    /// 0x007A3BC3 and 0x007A3BC9: no movement record, or one already in state 4, and the walker is left be and not kept.
    #[test]
    fn keep_walker_out_of_conversation_skips_a_walker_with_no_record_or_already_waiting() {
        let mut keep = ten_box();
        let toward = Vec2::new(1.0, 0.0);
        assert!(!keep.keep_walker_out_of_conversation(true, None, 1, Vec2::new(-1.0, 5.0), toward, 1.0));
        assert!(!keep.keep_walker_out_of_conversation(true, Some(KEPT_STATE), 1, Vec2::new(-1.0, 5.0), toward, 1.0));
        assert!(keep.kept.is_empty());
        // Any other state (nothing, search again, settling) is looked at.
        for state in [0, 2, 3] {
            assert!(keep.keep_walker_out_of_conversation(true, Some(state), 1, Vec2::new(-1.0, 5.0), toward, 1.0));
        }
    }

    /// 0x007A3C52-0x007A3C67: a walker outside the box whose point ahead is inside it is held (state 4, timer 0x7FFFFFFF, which is
    /// what the walk step writes through `Blocked::keep`) and its id added to the kept list.
    #[test]
    fn keep_walker_out_of_conversation_holds_and_keeps_a_walker_stepping_in() {
        let mut keep = ten_box();
        assert!(keep.keep_walker_out_of_conversation(true, Some(0), 7, Vec2::new(-1.5, 5.0), Vec2::new(1.0, 0.0), 1.0));
        assert_eq!(keep.kept, [7].into());
        let mut blocked = crate::ai::in_way::Blocked::Clear;
        blocked.keep();
        assert_eq!(blocked, crate::ai::in_way::Blocked::Waiting(KEPT_TIMER));
        assert_eq!(blocked.state(), KEPT_STATE);
        assert_eq!(KEPT_TIMER, 0x7FFF_FFFF);
        // From below, along y, the same.
        assert!(keep.keep_walker_out_of_conversation(true, Some(0), 8, Vec2::new(5.0, -0.5), Vec2::new(0.0, 1.0), 1.0));
        assert_eq!(keep.kept, [7, 8].into());
    }

    /// The first IsPointInBounds (0x007A3C39): a walker already inside the box is not held, even walking deeper in.
    #[test]
    fn keep_walker_out_of_conversation_leaves_a_walker_already_inside() {
        let mut keep = ten_box();
        assert!(!keep.keep_walker_out_of_conversation(true, Some(0), 1, Vec2::new(5.0, 5.0), Vec2::new(1.0, 0.0), 1.0));
        assert!(keep.kept.is_empty());
    }

    /// The second IsPointInBounds (0x007A3C49): a walker outside whose point ahead is outside too is not held, and nor is one
    /// walking away from the box.
    #[test]
    fn keep_walker_out_of_conversation_leaves_a_walker_whose_point_ahead_is_outside() {
        let mut keep = ten_box();
        assert!(!keep.keep_walker_out_of_conversation(
            true,
            Some(0),
            1,
            Vec2::new(-5.0, 5.0),
            Vec2::new(1.0, 0.0),
            1.0
        ));
        assert!(!keep.keep_walker_out_of_conversation(
            true,
            Some(0),
            1,
            Vec2::new(-1.0, 5.0),
            Vec2::new(-1.0, 0.0),
            1.0
        ));
        assert!(keep.kept.is_empty());
    }

    /// 0x007A3BEF `FADD ST0,ST0`: the point looked at is two personal spaces ahead, not one.
    #[test]
    fn keep_walker_out_of_conversation_looks_two_personal_spaces_ahead() {
        let mut keep = ten_box();
        let toward = Vec2::new(1.0, 0.0);
        // 1.5 m out with a space of 1.0: one space ahead (-0.5) is outside, two (0.5) inside.
        assert!(keep.keep_walker_out_of_conversation(true, Some(0), 1, Vec2::new(-1.5, 5.0), toward, 1.0));
        // 2.5 m out with a space of 1.0: two spaces ahead (-0.5) is still outside.
        assert!(!keep.keep_walker_out_of_conversation(true, Some(0), 2, Vec2::new(-2.5, 5.0), toward, 1.0));
        // The same 2.5 m with a space of 1.5: three metres ahead (0.5) is inside.
        assert!(keep.keep_walker_out_of_conversation(true, Some(0), 3, Vec2::new(-2.5, 5.0), toward, 1.5));
        assert_eq!(keep.kept, [1, 3].into());
    }

    /// IsPointInBounds 0x0068CCF0 (`TEST AH,0x41` after each compare): the box is strict, so a point ahead exactly on its edge is
    /// outside, and a walker standing on the edge counts as outside too.
    #[test]
    fn keep_walker_out_of_conversation_counts_the_edge_as_outside() {
        let mut keep = ten_box();
        let toward = Vec2::new(1.0, 0.0);
        assert!(!keep.keep_walker_out_of_conversation(true, Some(0), 1, Vec2::new(-2.0, 5.0), toward, 1.0));
        assert!(keep.keep_walker_out_of_conversation(true, Some(0), 2, Vec2::new(0.0, 5.0), toward, 1.0));
        assert_eq!(keep.kept, [2].into());
    }

    /// `GameModeDialog::ShowLine` 0x0068E250, 0x0068EA0A-0x0068EA77: a line with no cut boxes its speaker's place and its camera
    /// partner's (MINPS, MAXPS), then takes a metre off each minimum and puts one on each maximum, in x and y.
    #[test]
    fn game_mode_dialog_show_line_boxes_the_speaker_and_partner_widened_by_a_metre() {
        let mut keep = KeepOut::default();
        keep.around(Vec3::new(3.0, -1.0, 5.0), Vec3::new(1.0, 2.0, 0.0));
        assert_eq!((keep.min, keep.max), (Vec2::new(0.0, -2.0), Vec2::new(4.0, 3.0)));
    }

    /// `GameModeDialog::ShowLine` 0x0068E250 (`GetStageBounds` called at 0x0068E5B9 into +0x2D0 and +0x2E0): a line cut's stage
    /// writes the box as the stage gives it; a stage that gives none leaves the box as it was.
    #[test]
    fn game_mode_dialog_show_line_sets_the_box_from_a_line_cuts_stage() {
        let mut keep = KeepOut::default();
        keep.around(Vec3::ZERO, Vec3::new(1.0, 1.0, 0.0));
        keep.from_stage(None);
        assert_eq!((keep.min, keep.max), (Vec2::new(-1.0, -1.0), Vec2::new(2.0, 2.0)));
        keep.from_stage(stage_bounds(
            &[Vec3::new(4.0, 2.0, 1.0)],
            Vec3::new(10.0, 0.0, 0.0),
            Quat::IDENTITY,
        ));
        assert_eq!((keep.min, keep.max), (Vec2::new(13.0, 1.0), Vec2::new(15.0, 3.0)));
    }

    /// `CutscenePlayer::GetStageBounds` (0x007D2CA0): with no stage file it answers false (0x007D2CE8) and writes nothing,
    /// so the box `ShowLine` keeps walkers out of stands as it was.
    #[test]
    fn get_stage_bounds_without_a_stage_file_leaves_the_box() {
        let mut keep = KeepOut::default();
        keep.around(Vec3::new(2.0, 3.0, 0.0), Vec3::new(4.0, 1.0, 0.0));
        let before = (keep.min, keep.max);
        keep.from_stage(None);
        assert_eq!((keep.min, keep.max), before);
    }

    /// `CutscenePlayer::GetStageBounds` (0x007D2CA0): with a stage file it answers `Stage::GetBounds` with the stage's position
    /// (+0xA0) as the move and its orientation (+0xB0) as the turn (0x007D2CD3..0x007D2CE0), and that becomes the box.
    #[test]
    fn get_stage_bounds_sets_the_box_from_the_stage_turned_then_moved() {
        let quarter = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), std::f32::consts::FRAC_PI_2);
        let bounds = stage_bounds(&[Vec3::new(2.0, 0.0, 0.0)], Vec3::new(10.0, 20.0, 0.0), quarter);
        let mut keep = KeepOut::default();
        keep.around(Vec3::ZERO, Vec3::new(1.0, 1.0, 0.0));
        keep.from_stage(bounds);
        // (2, 0) turned a quarter is (0, 2); moved to (10, 22); widened by one.
        assert!((keep.min - Vec2::new(9.0, 21.0)).length() < 1e-4, "{:?}", keep.min);
        assert!((keep.max - Vec2::new(11.0, 23.0)).length() < 1e-4, "{:?}", keep.max);
    }

    /// `CutscenePlayer::GetStageBounds` (0x007D2CA0): a stage file with no place or camera gets false from `Stage::GetBounds`,
    /// which it passes on (0x007D2CE5), so the box stands as it was.
    #[test]
    fn get_stage_bounds_of_an_empty_stage_leaves_the_box() {
        let mut keep = KeepOut::default();
        keep.around(Vec3::new(2.0, 3.0, 0.0), Vec3::new(4.0, 1.0, 0.0));
        let before = (keep.min, keep.max);
        keep.from_stage(stage_bounds(&[], Vec3::new(10.0, 20.0, 0.0), Quat::IDENTITY));
        assert_eq!((keep.min, keep.max), before);
    }

    /// `Actor::CollectDependencies` (0x007D7180): an actor with a camera target depends on the actor of that id
    /// (0x007D7188..0x007D71AF); one with none (-1) adds nothing for it.
    #[test]
    fn collect_dependencies_takes_the_camera_target() {
        let ids = [5, 6];
        let deps = actor_dependencies(&ids, &[Some(6), None], &[vec![], vec![]]);
        assert_eq!(deps, vec![vec![1], vec![]]);
    }

    /// `Actor::CollectDependencies` (0x007D7180): after the camera target, each action is asked in order (0x007D71B4..
    /// 0x007D7206), a LinkToActor adding its target (0x007D7210), so the links follow the camera target in action order.
    #[test]
    fn collect_dependencies_puts_the_camera_target_before_the_links_in_action_order() {
        let ids = [1, 2, 3, 4];
        let deps = actor_dependencies(
            &ids,
            &[Some(4), None, None, None],
            &[vec![3, 2], vec![], vec![], vec![]],
        );
        assert_eq!(deps[0], vec![3, 2, 1]);
    }

    /// `Actor::CollectDependencies` (0x007D7180): an id no actor has adds nothing, as a camera target (0x007D71A6) or as a
    /// link's target (0x007D7228).
    #[test]
    fn collect_dependencies_drops_an_id_no_actor_has() {
        let ids = [1, 2];
        let deps = actor_dependencies(&ids, &[Some(9), None], &[vec![8, 2], vec![]]);
        assert_eq!(deps[0], vec![1]);
    }

    /// `Actor::CollectDependencies` (0x007D7180): a shared id is the first actor of it (`FindActorById` 0x007D0470), and each
    /// reference is pushed, none merged (`push_back` at 0x007D71AF and 0x007D7232), so an actor can be listed twice.
    #[test]
    fn collect_dependencies_takes_the_first_of_an_id_and_keeps_repeats() {
        let ids = [1, 2, 2];
        let deps = actor_dependencies(&ids, &[Some(2), None, None], &[vec![2], vec![], vec![]]);
        assert_eq!(deps[0], vec![1, 1]);
    }

    /// `ActionLinkToActor::CollectDependencies` (0x007D7210): a link adds the actor of its target id (+0x28, `FindActorById`
    /// 0x007D0470) to its actor's dependencies.
    #[test]
    fn link_to_actor_collect_dependencies_adds_the_linked_actor() {
        let ids = [7, 8];
        let deps = actor_dependencies(&ids, &[None, None], &[vec![], vec![7]]);
        assert_eq!(deps, vec![vec![], vec![0]]);
    }

    /// `ActionLinkToActor::CollectDependencies` (0x007D7210): a link to an id no actor has adds nothing (the JZ at 0x007D7228).
    #[test]
    fn link_to_actor_collect_dependencies_adds_nothing_for_a_missing_id() {
        let ids = [7, 8];
        let deps = actor_dependencies(&ids, &[None, None], &[vec![9], vec![]]);
        assert_eq!(deps[0], Vec::<usize>::new());
    }

    /// `ActionLinkToActor::CollectDependencies` (0x007D7210): a link to an id two actors share adds the first of them
    /// (`FindActorById` 0x007D0470).
    #[test]
    fn link_to_actor_collect_dependencies_takes_the_first_actor_of_a_shared_id() {
        let ids = [1, 5, 5];
        let deps = actor_dependencies(&ids, &[None, None, None], &[vec![5], vec![], vec![]]);
        assert_eq!(deps[0], vec![1]);
    }

    /// `CutscenePlayer::SortActors` (0x007E2D70) over `CollectDependencies` (0x007D7180): an actor comes after the one its
    /// camera aims at and the one it is linked to.
    #[test]
    fn collect_dependencies_puts_a_camera_target_and_a_link_target_first_in_the_sort() {
        let ids = [1, 2, 3];
        let deps = actor_dependencies(&ids, &[Some(2), None, None], &[vec![3], vec![], vec![]]);
        let order = sort_actors(&deps, &[false, false, false]);
        assert_eq!(order, vec![1, 2, 0]);
    }

    /// `CutscenePlayer::SortActors` (0x007E2D70): each round takes an actor with nothing left to wait for and drops it from
    /// the others' lists (0x007E2E41..0x007E2FD8), so a chain comes out target first.
    #[test]
    fn sort_actors_0x007e2d70_puts_each_actor_after_what_it_depends_on() {
        assert_eq!(sort_actors(&[vec![1], vec![2], vec![]], &[false; 3]), vec![2, 1, 0]);
    }

    /// `CutscenePlayer::SortActors` (0x007E2D70): the walk stops at the first remaining entry with an empty list
    /// (0x007E2E61), so free actors keep their order and a freed one waits behind earlier free ones.
    #[test]
    fn sort_actors_0x007e2d70_takes_the_first_free_actor() {
        assert_eq!(sort_actors(&[vec![], vec![], vec![]], &[false; 3]), vec![0, 1, 2]);
        assert_eq!(sort_actors(&[vec![2], vec![], vec![]], &[false; 3]), vec![1, 2, 0]);
    }

    /// `CutscenePlayer::SortActors` (0x007E2D70): when every remaining actor still waits (a cycle, or an actor waiting on
    /// itself), the first remaining one is taken (0x007E2ECB/0x007E2F05) and every actor still comes out once.
    #[test]
    fn sort_actors_0x007e2d70_breaks_a_cycle_with_the_first_remaining_actor() {
        assert_eq!(sort_actors(&[vec![1], vec![0], vec![]], &[false; 3]), vec![2, 0, 1]);
        assert_eq!(sort_actors(&[vec![0], vec![]], &[false; 2]), vec![1, 0]);
        assert_eq!(sort_actors(&[vec![0]], &[false]), vec![0]);
    }

    /// `CutscenePlayer::SortActors` (0x007E2D70): the placed actor is removed from the lists by value
    /// (`ListRemoveValue` 0x00745230 -> `std::list::remove` 0x00744D50, which removes every copy), so an actor that waits
    /// twice on one actor is free as soon as that one is placed.
    #[test]
    fn sort_actors_0x007e2d70_removes_every_copy_of_a_placed_actor() {
        assert_eq!(sort_actors(&[vec![1, 1], vec![], vec![]], &[false; 3]), vec![1, 0, 2]);
    }

    /// `CutscenePlayer::SortActors` (0x007E2D70): after the sort, the first Master actor (+0x24) in the sorted order is moved
    /// to the front (`RemoveAt`, then `InsertAt` 0, 0x007E2FE6..0x007E3058); a later Master stays where it is.
    #[test]
    fn sort_actors_0x007e2d70_moves_the_first_master_in_sorted_order_to_the_front() {
        // Sorted: [0, 2, 1]; actor 2 is the first Master in that order, though actor 1 has the lower index.
        assert_eq!(
            sort_actors(&[vec![], vec![2], vec![]], &[false, true, true]),
            vec![2, 0, 1]
        );
    }

    /// `CutscenePlayer::SortActors` (0x007E2D70): with no Master actor the search runs off the list's end (0x007E2FF9) and the
    /// sorted order stands.
    #[test]
    fn sort_actors_0x007e2d70_keeps_the_sorted_order_with_no_master() {
        assert_eq!(sort_actors(&[vec![1], vec![], vec![]], &[false; 3]), vec![1, 0, 2]);
    }

    /// `GetExtendedGadOrientation` (0x007D3A90): with no extended entries the answer is the identity (`UnitW`, 0x007D3A99),
    /// the loop never entered (0x007D3AC4).
    #[test]
    fn get_extended_gad_orientation_of_no_entries_is_the_identity() {
        assert_eq!(get_extended_gad_orientation(&[]), Quat::IDENTITY);
    }

    /// `GetExtendedGadOrientation` (0x007D3A90): only an entry that is direct (word below 0) and sets ApplyFutureGads (+0x20)
    /// is multiplied in (0x007D3B65..0x007D3B74); one without the flag, or a blend one of any weight, even 0, is skipped.
    #[test]
    fn get_extended_gad_orientation_takes_only_direct_entries_with_apply_future_gads() {
        let entry = |weight: Option<f32>, future: bool| Extended {
            position: Vec3::ZERO,
            orientation: Quat::from_rotation_z(0.5),
            weight,
            future,
        };
        assert_eq!(
            get_extended_gad_orientation(&[entry(None, true)]),
            Quat::from_rotation_z(0.5)
        );
        assert_eq!(get_extended_gad_orientation(&[entry(None, false)]), Quat::IDENTITY);
        assert_eq!(get_extended_gad_orientation(&[entry(Some(0.0), true)]), Quat::IDENTITY);
        assert_eq!(get_extended_gad_orientation(&[entry(Some(1.0), true)]), Quat::IDENTITY);
    }

    /// `GetExtendedGadOrientation` (0x007D3A90): in list order, each entry goes on the left of the product,
    /// `Multiply(out, entry, product)` (0x007D3B80), so the later entry's turn is applied after the earlier one's.
    #[test]
    fn get_extended_gad_orientation_puts_each_later_entry_on_the_left() {
        let quarter = std::f32::consts::FRAC_PI_2;
        let entry = |orientation: Quat| Extended {
            position: Vec3::ZERO,
            orientation,
            weight: None,
            future: true,
        };
        let (about_z, about_x) = (Quat::from_rotation_z(quarter), Quat::from_rotation_x(quarter));
        let product = get_extended_gad_orientation(&[entry(about_z), entry(about_x)]);
        assert_eq!(product, about_x * about_z);
        // +x turned a quarter about z is +y; then a quarter about x takes +y to +z.
        assert!(near(product.rotate(Vec3::X), Vec3::Z), "{:?}", product.rotate(Vec3::X));
    }

    /// `Stage::GetBounds` (0x007D2170): no places and no cameras is no bounds (0x007D21AD).
    #[test]
    fn stage_bounds_none_without_points() {
        assert_eq!(stage_bounds(&[], Vec3::new(1.0, 2.0, 3.0), Quat::IDENTITY), None);
    }

    /// `Stage::GetBounds` (0x007D2170): each point is the stage's place plus the point turned by the stage's orientation
    /// (`RotateVector`, then `ADDPS`), not turned after the move.
    #[test]
    fn stage_bounds_turns_each_point_then_moves_it() {
        let quarter = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), std::f32::consts::FRAC_PI_2);
        let (min, max) = stage_bounds(&[Vec3::new(1.0, 0.0, 0.0)], Vec3::new(10.0, 0.0, 0.0), quarter).unwrap();
        assert!(near(min, Vec3::new(9.0, 0.0, -1.0)), "{min:?}");
        assert!(near(max, Vec3::new(11.0, 2.0, 1.0)), "{max:?}");
    }

    /// `Stage::GetBounds` (0x007D2170): the box is the per-axis minimum and maximum over all the points, each axis on its own.
    #[test]
    fn stage_bounds_is_the_per_axis_extent_of_all_points() {
        let points = [
            Vec3::new(3.0, -4.0, 0.0),
            Vec3::new(-2.0, 5.0, 1.0),
            Vec3::new(0.0, 0.0, -6.0),
        ];
        let (min, max) = stage_bounds(&points, Vec3::ZERO, Quat::IDENTITY).unwrap();
        assert_eq!(min, Vec3::new(-3.0, -5.0, -7.0));
        assert_eq!(max, Vec3::new(4.0, 6.0, 2.0));
    }

    /// `Stage::GetBounds` (0x007D2170): the extent is widened by 1.0 on each axis, both ends (0x007D227E..0x007D22A7).
    #[test]
    fn stage_bounds_widens_by_one_each_side() {
        let (min, max) = stage_bounds(
            &[Vec3::new(0.0, 0.0, 0.0), Vec3::new(4.0, 2.0, 1.0)],
            Vec3::new(10.0, 0.0, 0.0),
            Quat::IDENTITY,
        )
        .unwrap();
        assert_eq!((min, max), (Vec3::new(9.0, -1.0, -1.0), Vec3::new(15.0, 3.0, 2.0)));
    }

    /// `Stage::GetBounds` (0x007D2170): a lone point gives the box one each side of it.
    #[test]
    fn stage_bounds_of_a_lone_point() {
        let (min, max) = stage_bounds(&[Vec3::new(2.0, -3.0, 0.5)], Vec3::ZERO, Quat::IDENTITY).unwrap();
        assert_eq!((min, max), (Vec3::new(1.0, -4.0, -0.5), Vec3::new(3.0, -2.0, 1.5)));
    }

    /// `Stage::GetBounds` (0x007D2170): the box starts at min 65505 and max -65505 (0x00B07ECC, 0x00B23194), so points all
    /// beyond them leave the start in place before the widening.
    #[test]
    fn stage_bounds_starts_from_plus_minus_65505() {
        let (min, max) = stage_bounds(&[Vec3::new(70000.0, -70000.0, 0.0)], Vec3::ZERO, Quat::IDENTITY).unwrap();
        assert_eq!(min, Vec3::new(65504.0, -70001.0, -1.0));
        assert_eq!(max, Vec3::new(70001.0, -65504.0, 1.0));
    }

    /// `FindActorByTag` (0x007D0510) returns at the first actor whose name is the tag (0x007D0586), in the array's order.
    #[test]
    fn find_actor_by_tag_0x007d0510_finds_the_first_named_actor() {
        assert_eq!(find_actor_by_tag(&["a", "b", "b", "a"], "b"), Some(1));
        assert_eq!(find_actor_by_tag(&["a", "b", "b", "a"], "a"), Some(0));
        assert_eq!(find_actor_by_tag(&["x", "y", "z"], "z"), Some(2));
    }

    /// The names are compared by `std::operator==` (0x004C0DE0, a `wstring::compare`): exact, with case and whitespace.
    #[test]
    fn find_actor_by_tag_0x007d0510_compares_exactly() {
        let names = ["guard", "Captain"];
        for tag in ["captain", "CAPTAIN", "Guard", " guard", "guard ", "guar", "guards"] {
            assert_eq!(find_actor_by_tag(&names, tag), None, "{tag}");
        }
        assert_eq!(find_actor_by_tag(&names, "Captain"), Some(1));
    }

    /// No actor named the tag, or no actors at all, is no actor (the null at 0x007D059E).
    #[test]
    fn find_actor_by_tag_0x007d0510_finds_nothing_without_a_name_match() {
        assert_eq!(find_actor_by_tag(&["a", "b"], "c"), None);
        assert_eq!(find_actor_by_tag(&[], "a"), None);
        assert_eq!(find_actor_by_tag(&[], ""), None);
    }

    /// The actor lists: lookups find the first match, the henchmen and the crust-parented go last in their order, a dependent
    /// follows what it waits for, and a skip ends the cut.
    #[test]
    fn actors_are_found_ordered_and_skipped_as_the_player_does() {
        assert_eq!(find_actor_by_id(&[5, 7, 7], 7), Some(1));
        assert_eq!(find_actor_by_tag(&["a", "b"], "b"), Some(1));
        let jumps = vec![
            vec![("p", 0.0, 4.0)],
            vec![("p", 1.0, 2.0)],
            vec![("p", 3.0, 6.0), ("q", 0.0, 9.0)],
        ];
        assert_eq!(
            find_actor_jumped_to_place_at(&jumps, "p", 2.0),
            Some(0),
            "the one that began by then and ends last"
        );
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "p", 3.5), Some(2));
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "z", 9.0), None);
        assert!(is_object_bound(&[3, 9], 9) && !is_object_bound(&[3, 9], 4));
        let tags: Vec<String> = ["HENCHMAN 2", "cam", "HENCHMAN 1", "pc"].map(String::from).to_vec();
        assert_eq!(
            move_henchman_actors_to_end(&tags),
            [1, 3, 2, 0],
            "the lower number first"
        );
        assert_eq!(move_crust_actors_to_end(&[true, false, true, false]), [1, 3, 0, 2]);
        assert_eq!(
            sort_actors(&[vec![1], vec![], vec![0]], &[false; 3]),
            [1, 0, 2],
            "a link follows its target"
        );
        assert_eq!(
            sort_actors(&[vec![], vec![], vec![]], &[false, false, true]),
            [2, 0, 1],
            "the flagged actor first"
        );
        assert_eq!(skip(0.0, 1.0).state, STATE_ENDING);
        assert!(!skip(2.0, 1.0).set_skipped);
    }

    /// Builds the tag list `move_henchman_actors_to_end` takes.
    fn tags(list: &[&str]) -> Vec<String> {
        list.iter().map(|t| t.to_string()).collect()
    }

    /// `MoveHenchmanActorsToEnd` (0x007D7E00): each actor whose tag starts `HENCHMAN ` is pushed to the end (0x007D7E88) and
    /// removed from its slot (0x007D7E90), so every henchman comes after every other actor.
    #[test]
    fn move_henchman_actors_to_end_0x007d7e00_puts_henchmen_after_the_rest() {
        let tags = tags(&["HENCHMAN 1", "a", "HENCHMAN 2", "b"]);
        assert_eq!(move_henchman_actors_to_end(&tags), [1, 3, 0, 2]);
        assert_eq!(
            move_henchman_actors_to_end(&self::tags(&["a", "b"])),
            [0, 1],
            "no henchman, nothing moves"
        );
    }

    /// 0x007D7E95..0x007D7E9E: after a removal the index steps back, so the actor moved up into the slot is checked too; two
    /// henchmen side by side both go, and the other actors keep their order.
    #[test]
    fn move_henchman_actors_to_end_0x007d7e00_keeps_the_others_in_order() {
        let tags = tags(&["x", "HENCHMAN 1", "HENCHMAN 2", "y", "z"]);
        assert_eq!(move_henchman_actors_to_end(&tags), [0, 3, 4, 1, 2]);
    }

    /// StartsWith (0x004C2E50) with `HENCHMAN `, 9: the prefix is matched case for case and with its space; a tag of just the
    /// nine characters matches, one shorter or spelled otherwise stays where it is.
    #[test]
    fn move_henchman_actors_to_end_0x007d7e00_matches_the_exact_prefix() {
        let tags = tags(&["henchman 1", "HENCHMAN1", "HENCHMAN_1", "HENCHMAN", "HENCHMAN ", "pc"]);
        assert_eq!(move_henchman_actors_to_end(&tags), [0, 1, 2, 3, 5, 4]);
    }

    /// 0x007D7F4F..0x007D7FD6: the henchmen are put in ascending order of the tag's tenth unit alone; a nine-unit tag reads its
    /// terminator there, 0, and comes first; `HENCHMAN 19` goes before `HENCHMAN 2` (its tenth unit is `1`).
    #[test]
    fn move_henchman_actors_to_end_0x007d7e00_orders_henchmen_by_the_tenth_unit() {
        let tags = tags(&["HENCHMAN 3", "HENCHMAN ", "HENCHMAN 19", "HENCHMAN 2"]);
        assert_eq!(move_henchman_actors_to_end(&tags), [1, 2, 3, 0]);
    }

    /// 0x007D7FD9: slot i is swapped with each later slot j whose key is strictly smaller, not a stable sort: of `2a`, `2b`,
    /// `1`, the `1` swaps with `2a` (the first slot), which lands after `2b`.
    #[test]
    fn move_henchman_actors_to_end_0x007d7e00_swaps_a_smaller_key_into_place() {
        let tags = tags(&["HENCHMAN 2a", "HENCHMAN 2b", "HENCHMAN 1"]);
        assert_eq!(move_henchman_actors_to_end(&tags), [2, 1, 0]);
    }

    /// `MoveCrustActorsToEnd` (0x007D80A0): each actor with a crust parent (+0x508 not -1, 0x007D80EA) is pushed to the end
    /// (0x007D8113) and removed from its slot (0x007D811B), so they all come after the rest, in the order they had.
    #[test]
    fn move_crust_actors_to_end_0x007d80a0_puts_crust_actors_after_the_rest() {
        assert_eq!(move_crust_actors_to_end(&[true, false, true, false]), [1, 3, 0, 2]);
        assert_eq!(
            move_crust_actors_to_end(&[false, false]),
            [0, 1],
            "no crust actor, nothing moves"
        );
        assert_eq!(
            move_crust_actors_to_end(&[true, true]),
            [0, 1],
            "all crust, their order kept"
        );
        assert_eq!(move_crust_actors_to_end(&[]), [] as [usize; 0]);
    }

    /// 0x007D8123: after a removal the index steps back, so the actor moved up into the slot is checked too; crust actors side
    /// by side all go, and the others keep their order.
    #[test]
    fn move_crust_actors_to_end_0x007d80a0_keeps_the_others_in_order() {
        assert_eq!(
            move_crust_actors_to_end(&[false, true, true, false, false]),
            [0, 3, 4, 1, 2]
        );
    }

    /// CutscenePlayer::Update (0x007E3D30) runs `MoveCrustActorsToEnd` (0x007E3DDF) over the list `MoveHenchmanActorsToEnd`
    /// (0x007E3DD8) left: a crust henchman goes after the henchmen without one, and the henchmen keep their number order.
    #[test]
    fn move_crust_actors_to_end_0x007d80a0_runs_over_the_henchman_order() {
        let tags: Vec<String> = ["HENCHMAN 1", "a", "HENCHMAN 3", "HENCHMAN 2", "b"]
            .map(String::from)
            .to_vec();
        assert_eq!(bind_order(&tags, &[true, false, false, false, true]), [1, 3, 2, 4, 0]);
    }

    /// `HasHeadtrackingAction` (0x007D09C0): any action of kind 28 (0x007D0A10), first, last or among others, is a head tracking.
    #[test]
    fn has_headtracking_action_finds_one_anywhere_in_the_list() {
        let ht = ActionKind::Headtracking as u8;
        assert_eq!(ht, 28);
        assert!(has_headtracking_action(&[ht]));
        assert!(has_headtracking_action(&[ht, 4, 7]), "first");
        assert!(has_headtracking_action(&[4, 7, ht]), "last");
        assert!(has_headtracking_action(&[4, ht, 7, ht]), "among others, twice");
    }

    /// `HasHeadtrackingAction` (0x007D09C0): no action of kind 28 is no head tracking, kinds next to 28 included.
    #[test]
    fn has_headtracking_action_is_false_without_kind_28() {
        assert!(!has_headtracking_action(&[4]));
        assert!(!has_headtracking_action(&[27, 29, 0, 255]));
    }

    /// `HasHeadtrackingAction` (0x007D09C0): an actor with no actions has none (the loop never runs, 0x007D09DE).
    #[test]
    fn has_headtracking_action_is_false_with_no_actions() {
        assert!(!has_headtracking_action(&[]));
    }

    /// 0x00691E23 / 0x00691E2A: with a marker the seconds have not reached, the skip seeks there and does nothing else: the
    /// cut is not ended, +0x1B4 is left clear.
    #[test]
    fn skip_cutscene_message_with_a_marker_ahead_only_seeks() {
        let mut clock = Clock::new(30.0, 10.0);
        clock.acc = 1.0;
        let mut stop_on_release = false;
        assert!(handle_message_skip_cutscene_message(
            &mut clock,
            &[0.5, 3.0, 6.0],
            &mut stop_on_release
        ));
        assert_eq!(clock.seek_target, 3.0, "the first marker above the seconds");
        assert!(!clock.ended);
        assert!(!stop_on_release);
    }

    /// 0x00691E32 / 0x00691E3F: with no marker left, or none at all, +0x1B4 is set and the cut is skipped to its end.
    #[test]
    fn skip_cutscene_message_with_no_marker_left_sets_the_byte_and_ends() {
        for markers in [&[][..], &[1.0, 2.0][..]] {
            let mut clock = Clock::new(30.0, 10.0);
            clock.acc = 2.0;
            let mut stop_on_release = false;
            assert!(!handle_message_skip_cutscene_message(
                &mut clock,
                markers,
                &mut stop_on_release
            ));
            assert!(clock.ended, "skipped to its end");
            assert!(stop_on_release, "+0x1B4 set");
            assert_eq!(clock.seek_target, 0.0, "no seek");
        }
    }

    /// A marker the seconds stand exactly on is passed over (SeekToNextSkipMarker's strict less-than): with it the last,
    /// the skip ends the cut.
    #[test]
    fn skip_cutscene_message_on_the_last_marker_ends() {
        let mut clock = Clock::new(30.0, 10.0);
        clock.acc = 4.0;
        let mut stop_on_release = false;
        assert!(!handle_message_skip_cutscene_message(
            &mut clock,
            &[2.0, 4.0],
            &mut stop_on_release
        ));
        assert!(clock.ended && stop_on_release);
    }

    /// Skip after skip: each goes to the next marker in turn, and only the one after the last ends the cut.
    #[test]
    fn skip_cutscene_message_goes_through_the_markers_then_ends() {
        let markers = [2.0, 5.0];
        let mut clock = Clock::new(30.0, 10.0);
        let mut stop_on_release = false;
        for &m in &markers {
            assert!(handle_message_skip_cutscene_message(
                &mut clock,
                &markers,
                &mut stop_on_release
            ));
            assert_eq!(clock.seek_target, m);
            assert!(!clock.ended && !stop_on_release);
            // The update that runs the seek brings the seconds to the marker.
            clock.acc = m;
        }
        assert!(!handle_message_skip_cutscene_message(
            &mut clock,
            &markers,
            &mut stop_on_release
        ));
        assert!(clock.ended && stop_on_release);
    }

    /// `HasRealignContAt` (0x007D0A50) adds 1e-4 in double: a start a float's ulp past `time + 1e-4` is outside, where a float sum
    /// rounds onto it.
    #[test]
    fn has_realign_cont_at_0x007d0a50_sums_in_double() {
        /// Fixture: a time the action is tested at.
        const TIME: f32 = 1.0;
        /// Fixture: a start whose float is 1.0001's nearest, a hair above the double 1.0001.
        const START: f32 = 1.0001;
        /// Fixture: a stop well past the time.
        const STOP: f32 = 2.0;
        assert!(TIME + SEEK_NEAR as f32 >= START, "a float sum would hold it");
        assert!(!has_realign_cont_at(&[(true, START, STOP)], TIME));
    }

    /// `HasRealignContAt` (0x007D0A50): a head tracking with RealignCont clear (+0x31, 0x007D0ACF) never holds the time.
    #[test]
    fn has_realign_cont_at_needs_realign_cont() {
        assert!(!has_realign_cont_at(&[(false, 1.0, 2.0)], 1.5));
        assert!(has_realign_cont_at(&[(true, 1.0, 2.0)], 1.5));
    }

    /// `HasRealignContAt` (0x007D0A50): a time strictly inside [start, stop] is held.
    #[test]
    fn has_realign_cont_at_holds_inside_the_interval() {
        assert!(has_realign_cont_at(&[(true, 1.0, 2.0)], 1.0));
        assert!(has_realign_cont_at(&[(true, 1.0, 2.0)], 1.25));
        assert!(has_realign_cont_at(&[(true, 1.0, 2.0)], 2.0));
        assert!(!has_realign_cont_at(&[(true, 1.0, 2.0)], 0.5));
        assert!(!has_realign_cont_at(&[(true, 1.0, 2.0)], 2.5));
    }

    /// `HasRealignContAt` (0x007D0A50): the start holds up to time + 1e-4 (0x007D0AEC): at time 0 a start of the float just under
    /// 1e-4 holds, the float just over it does not.
    #[test]
    fn has_realign_cont_at_start_edge_has_1e4_slack() {
        let under = 1e-4_f32;
        let over = f32::from_bits(under.to_bits() + 1);
        assert!(f64::from(under) < SEEK_NEAR && f64::from(over) > SEEK_NEAR);
        assert!(has_realign_cont_at(&[(true, under, 1.0)], 0.0));
        assert!(!has_realign_cont_at(&[(true, over, 1.0)], 0.0));
    }

    /// `HasRealignContAt` (0x007D0A50): the stop holds while time - 1e-4 <= stop (0x007D0AFC): a stop of 0 holds at the float just
    /// under 1e-4, not at the float just over it.
    #[test]
    fn has_realign_cont_at_stop_edge_has_1e4_slack() {
        let under = 1e-4_f32;
        let over = f32::from_bits(under.to_bits() + 1);
        assert!(has_realign_cont_at(&[(true, -1.0, 0.0)], under));
        assert!(!has_realign_cont_at(&[(true, -1.0, 0.0)], over));
    }

    /// `HasRealignContAt` (0x007D0A50): one holding action among others is enough; none, or none holding, is false.
    #[test]
    fn has_realign_cont_at_any_one_is_enough() {
        let miss = (true, 5.0, 6.0);
        let off = (false, 0.0, 10.0);
        let hit = (true, 1.0, 2.0);
        assert!(has_realign_cont_at(&[miss, off, hit], 1.5));
        assert!(has_realign_cont_at(&[hit, miss], 1.5));
        assert!(!has_realign_cont_at(&[miss, off], 1.5));
        assert!(!has_realign_cont_at(&[], 1.5));
    }

    /// The exe's rules for what a cut does to its actors: a jump made at bind only from a start at or before 0; the active camera kept
    /// by id -1; a snap moving both places by the same difference; a clip's applied travel given back only when applied directly;
    /// the movie started once, stopped at its length; the henchman's animations stripped after the first.
    #[test]
    fn actor_actions_follow_the_exes_rules() {
        assert!(jump_applies_at_bind(0.0) && !jump_applies_at_bind(0.5));
        assert_eq!(
            trace_ground_height(&[(1.0, false), (5.0, true), (3.0, false)]),
            Some(3.0)
        );
        assert_eq!(trace_ground_height(&[(5.0, true)]), None);
        let (base, local) = snap_to_walkmesh(
            Vec3::new(0.0, 0.0, 5.0),
            Some(Vec3::new(0.0, 0.0, 2.0)),
            Vec3::new(1.0, 1.0, 5.0),
            Vec3::new(0.0, 0.0, 5.0),
        )
        .unwrap();
        assert_eq!((base, local), (Vec3::new(1.0, 1.0, 2.0), Vec3::new(0.0, 0.0, 2.0)));
        assert!(snap_to_walkmesh(Vec3::ZERO, None, Vec3::ZERO, Vec3::ZERO).is_none());
        let local = get_stage_local_position(Vec3::new(5.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY);
        assert_eq!(local, Vec3::new(4.0, 0.0, 0.0));
        // A link's offset: the place less the origin's, turned back by the origin's orientation; a link ends at its length.
        let quarter = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), std::f32::consts::FRAC_PI_2);
        let (p, o) = link_offset(
            Vec3::new(2.0, 1.0, 0.0),
            quarter * quarter,
            Vec3::new(1.0, 1.0, 0.0),
            quarter,
        );
        assert!(
            (p.x).abs() < 1e-5 && (p.y + 1.0).abs() < 1e-5 && p.z.abs() < 1e-5,
            "{p:?}"
        );
        let expect = quarter;
        assert!((o.z - expect.z).abs() < 1e-5 && (o.w - expect.w).abs() < 1e-5);
        assert!(link_attached(1.0, 3.0, 1.9) && !link_attached(1.0, 3.0, 2.0) && !link_attached(1.0, 3.0, 2.5));
        assert_eq!(movie_step(true, false, 0.0, 0.1, 5.0), MovieStep::Nothing);
        assert_eq!(movie_step(false, false, 0.0, 0.1, 5.0), MovieStep::StartAndAdvance);
        assert_eq!(movie_step(false, true, 5.0, 0.1, 5.0), MovieStep::Stop);
        assert_eq!(movie_step(false, true, 2.0, 0.1, 5.0), MovieStep::Advance);
        assert_eq!(speak_line_pause(false, true, true), Some(true));
        assert_eq!(speak_line_pause(true, true, true), None);
        // (the henchman actions' rule is tested in crates/core/tests/cutscene.rs)
    }

    /// `ActionPlayMovie::Update` 0x007CE740: while the player seeks (state 5, `JZ` at 0x007CE776) a run neither starts, stops
    /// nor moves the movie on, started or not.
    #[test]
    fn play_movie_update_does_nothing_while_seeking() {
        assert_eq!(movie_step(true, false, 0.0, 0.1, 5.0), MovieStep::Nothing);
        assert_eq!(movie_step(true, true, 5.0, 0.1, 5.0), MovieStep::Nothing);
        assert_eq!(movie_step(true, true, 2.0, 0.1, 5.0), MovieStep::Nothing);
    }

    /// `ActionPlayMovie::Update` 0x007CE740: not started, the movie starts only where `tLocal < 0.001` (0x007CE795) and
    /// `tLocal - dt <= 0` (0x007CE7AA); out of that window the run only moves it on (0x007CE841 -> 0x007CE80D).
    #[test]
    fn play_movie_update_starts_only_in_its_first_run_window() {
        assert_eq!(movie_step(false, false, 0.0, 0.1, 5.0), MovieStep::StartAndAdvance);
        assert_eq!(movie_step(false, false, 0.0005, 0.1, 5.0), MovieStep::StartAndAdvance);
        assert_eq!(
            movie_step(false, false, 0.0005, 0.0005, 5.0),
            MovieStep::StartAndAdvance,
            "tLocal - dt == 0"
        );
        assert_eq!(
            movie_step(false, false, 0.001, 0.1, 5.0),
            MovieStep::Advance,
            "tLocal at 0.001"
        );
        assert_eq!(
            movie_step(false, false, 0.0005, 0.0001, 5.0),
            MovieStep::Advance,
            "tLocal - dt > 0"
        );
        assert_eq!(movie_step(false, false, 2.0, 0.1, 5.0), MovieStep::Advance);
    }

    /// `ActionPlayMovie::Update` 0x007CE740: the run that starts the movie falls through to the advance (0x007CE809 ->
    /// 0x007CE80D), so it is moved on to `tLocal` in the same run, never only started.
    #[test]
    fn play_movie_update_start_also_advances() {
        assert_ne!(movie_step(false, false, 0.0, 0.1, 5.0), MovieStep::Start);
        assert_eq!(movie_step(false, false, 0.0, 0.1, 5.0), MovieStep::StartAndAdvance);
    }

    /// `ActionPlayMovie::Update` 0x007CE740: started, a run with `stop - start <= tLocal` (FCOMPP, `JP` not taken at
    /// 0x007CE85E) calls the action's Stop and returns without moving the movie on; exactly at the length stops it too.
    #[test]
    fn play_movie_update_stops_at_or_past_its_length() {
        assert_eq!(movie_step(false, true, 5.0, 0.1, 5.0), MovieStep::Stop);
        assert_eq!(movie_step(false, true, 6.0, 0.1, 5.0), MovieStep::Stop);
    }

    /// `ActionPlayMovie::Update` 0x007CE740: started, a run before its length moves the movie on (slot 0x24 at 0x007CE82C)
    /// and does not stop it, the start window not looked at again.
    #[test]
    fn play_movie_update_advances_before_its_length() {
        assert_eq!(movie_step(false, true, 2.0, 0.1, 5.0), MovieStep::Advance);
        assert_eq!(movie_step(false, true, 4.999, 0.1, 5.0), MovieStep::Advance);
        assert_eq!(
            movie_step(false, true, 0.0, 0.1, 5.0),
            MovieStep::Advance,
            "not started again"
        );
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
    /// made starts on its first run inside the window (`ActionPlayMovie::Update` 0x007CE740), unless the cut is seeking.
    #[test]
    fn action_play_movie_0x007dcf20_begins_not_started() {
        assert_eq!(movie_step(false, false, 0.0, 0.1, 5.0), MovieStep::StartAndAdvance);
        assert_eq!(movie_step(true, false, 0.0, 0.1, 5.0), MovieStep::Nothing);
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

    /// ActionSpeakLine::SetPaused 0x007CE6B0: no face player, the sound playing, `paused` set (`CMP byte ptr [ESP+0x8], 0x0`
    /// at 0x007CE6D1 not zero): the sound is paused (CALL 0x005B6670 at 0x007CE6DB).
    #[test]
    fn speak_line_set_paused_pauses_a_playing_sound_with_no_face_player() {
        assert_eq!(speak_line_pause(false, true, true), Some(true));
    }

    /// ActionSpeakLine::SetPaused 0x007CE6B0: no face player, the sound playing, `paused` clear (JZ 0x007CE6E4): the sound is
    /// resumed (CALL 0x005B6690), not left alone.
    #[test]
    fn speak_line_set_paused_resumes_a_playing_sound_with_no_face_player() {
        assert_eq!(speak_line_pause(false, true, false), Some(false));
    }

    /// ActionSpeakLine::SetPaused 0x007CE6B0: a face player (0x007CE3A0 non-null, JNZ 0x007CE6BD to the return) leaves the
    /// sound alone, playing or not, pause or resume.
    #[test]
    fn speak_line_set_paused_leaves_the_sound_to_a_face_player() {
        for playing in [false, true] {
            for paused in [false, true] {
                assert_eq!(
                    speak_line_pause(true, playing, paused),
                    None,
                    "playing {playing}, paused {paused}"
                );
            }
        }
    }

    /// ActionSpeakLine::SetPaused 0x007CE6B0: a sound not playing, or none (IsPlaying false, JZ 0x007CE6CF; +0x64 null,
    /// JZ 0x007CE6C4), is neither paused nor resumed, even with no face player.
    #[test]
    fn speak_line_set_paused_leaves_a_sound_not_playing() {
        assert_eq!(speak_line_pause(false, false, true), None);
        assert_eq!(speak_line_pause(false, false, false), None);
    }

    /// CutscenePlayer::SetBlockingLoad 0x007CD010, false (`AND byte ptr [ECX+0x99], 0xFE` at 0x007CD021): bit 0 cleared, the
    /// rest kept.
    #[test]
    fn set_blocking_load_false_clears_bit_zero_alone() {
        assert_eq!(set_blocking_load(0xFF, false), 0xFE);
        assert_eq!(set_blocking_load(0b11, false), 0b10);
        assert_eq!(set_blocking_load(0b10, false), 0b10);
        assert_eq!(set_blocking_load(0, false), 0);
    }

    /// 0x007CD017 `AND byte ptr [ECX+0x99], 0x1`: a true value keeps bit 0 as it was, never sets it, and clears every other bit
    /// (Start's bit 1 too).
    #[test]
    fn set_blocking_load_true_keeps_bit_zero_and_clears_the_rest() {
        assert_eq!(set_blocking_load(0, true), 0);
        assert_eq!(set_blocking_load(0b10, true), 0);
        assert_eq!(set_blocking_load(0b11, true), 1);
        assert_eq!(set_blocking_load(0xFF, true), 1);
    }

    /// 0x007CD010-0x007CD015 `CMP byte 0` / `JZ`: any non-zero byte is true; only 0 takes the clearing branch.
    #[test]
    fn set_blocking_load_takes_any_non_zero_value_as_true() {
        for byte in [1u8, 2, 0x80, 0xFF] {
            assert_eq!(set_blocking_load(0b11, byte != 0), 1, "value {byte}");
        }
        assert_eq!(set_blocking_load(0b11, 0u8 != 0), 0b10);
    }

    /// `ActionPlayMovie::Reset` (0x007CE920): CMP [player + 0x94], 5 / JZ to the RET (0x007CE929..0x007CE930), so a seek
    /// leaves the movie playing.
    #[test]
    fn action_play_movie_reset_0x007ce920_does_nothing_while_seeking() {
        assert_eq!(STATE_SEEKING, 5);
        assert!(!movie_reset_acts(true));
    }

    #[test]
    fn action_play_movie_reset_0x007ce920_stops_and_closes_in_any_other_state() {
        // Every state but 5 takes the Stop (0x007CE937) and the player's close (0x007CE950).
        for state in [PLAYER_DEFAULT_STATE, STATE_PLAYING, STATE_FAILED, STATE_ENDING] {
            assert!(movie_reset_acts(state == STATE_SEEKING), "state {state}");
        }
    }

    /// `ActionAnimateFace::SetPaused` (0x007CE990): the facial player is fetched (CALL 0x007CE3A0) and dropped, `paused` unread,
    /// so a face plays on through a cut's pause; and a line with a face leaves its sound alone too (`ActionSpeakLine::SetPaused`).
    #[test]
    fn action_animate_face_set_paused_0x007ce990_never_pauses_the_face() {
        const { assert!(!ANIMATE_FACE_PAUSES) };
        for paused in [true, false] {
            assert_eq!(speak_line_pause(true, true, paused), None, "paused {paused}");
        }
    }

    /// `Actor::Bind` 0x007E36B0 (0x007E37EF..0x007E3837): the put-back flag it hands `BindObjectToActor` is set where the cut
    /// has no conversation (+0x23C zero, the JZ at 0x007E37FC), whoever the object is; in a conversation's cut only where
    /// the cut's +0x11D flag is set (0x007E37FE) and the object is the party's leader (0x007E3827).
    #[test]
    fn actor_bind_0x007e36b0_puts_back_all_of_a_scripts_cut_and_a_flagged_lines_leader() {
        assert!(bind_put_back(false, false, 1, 2));
        assert!(bind_put_back(false, true, 1, 1));
        assert!(bind_put_back(true, true, 2, 2));
        assert!(!bind_put_back(true, true, 1, 2), "not the leader");
        assert!(!bind_put_back(true, false, 2, 2), "the leader, the flag clear");
    }

    /// 0x007E0D72, 0x007E0DA5: an actor whose id (+0x1C) is -1 is destroyed and none is answered.
    #[test]
    fn add_actor_0x007e0d20_drops_an_actor_of_id_minus_one() {
        assert!(!actor_kept(-1));
    }

    /// 0x007E0D7D, 0x007E0D8A: any other id is pushed onto the list, 0 and other negatives too.
    #[test]
    fn add_actor_0x007e0d20_keeps_every_other_id() {
        for id in [0, 1, 7, -2, i32::MIN, i32::MAX] {
            assert!(actor_kept(id), "{id}");
        }
    }

    /// 0x007E0D8A: the kept actors are pushed back as `Load` adds them, so they keep the file's order, each dropped one gone.
    #[test]
    fn add_actor_0x007e0d20_keeps_the_files_order() {
        let mut ids = vec![4, -1, 2, 0, -1, -3, 9];
        ids.retain(|&id| actor_kept(id));
        assert_eq!(ids, [4, 2, 0, -3, 9]);
    }

    /// The file's id is unsigned (`CutsceneActor::id`); its all-ones value is the -1 the exe compares against.
    #[test]
    fn add_actor_0x007e0d20_takes_an_unsigned_all_ones_id_as_minus_one() {
        assert!(!actor_kept(u32::MAX.cast_signed()));
        assert!(actor_kept(0x7FFF_FFFF_u32.cast_signed()));
    }

    /// A cut's actors bind and start as the exe's do: put back unless it is a line cut (except the leader when flagged), the
    /// pose's idle clip crossfades over the first half second and loops after its length, and the player starts at 45 degrees.
    #[test]
    fn binding_and_the_followers_pose_follow_the_exe() {
        assert!(
            bind_put_back(false, false, 1, 2) && !bind_put_back(true, true, 1, 2) && bind_put_back(true, true, 2, 2)
        );
        assert!(actor_kept(3) && !actor_kept(-1));
        assert_eq!(
            (PLAYER_DEFAULT_FOV, initial_fps(0.0), initial_fps(24.0)),
            (45.0, 30.0, 24.0)
        );
        assert!(is_cut_header(&[b"GFF V4.0".as_slice(), &[0u8; 24]].concat()) && !is_cut_header(b"GFF V3.2"));
        assert!(dispatch_mapped_sounds(true, true) && !dispatch_mapped_sounds(false, true));
        assert!(!movie_reset_acts(true) && !ANIMATE_FACE_PAUSES);
    }

    /// A pose timer with a transition from pose 2 to pose 4, starting at `start`, of `length`, `rate` and `offset`.
    fn transition_timer(start: f32, length: f32, rate: f32, offset: f32) -> PoseTimer {
        PoseTimer {
            pose: Some(4),
            previous: Some(2),
            start,
            length,
            rate,
            offset,
            entering: true,
            transition: true,
            stripped: false,
        }
    }

    /// `UpdateFollowerAniHack` (0x007D6140): before the transition's start the entering clip at `t + offset`; through its first
    /// half second the entering clip fades out by twice the time since the start as the transition clip fades in at that time;
    /// past 0.5 the entering clip is gone (at exactly 0.5 it is still weighted, at 0); once the transition's length has run, the
    /// loop at `((t - length) - start) * rate`, its offset zeroed by the entering clip. Each weight is out of `1 - blend`.
    #[test]
    fn update_follower_ani_hack_0x007d6140_plays_entering_transition_then_loop() {
        let timer = transition_timer(1.0, 2.0, 2.0, 7.0);
        assert_eq!(
            follower_pose_step(0.5, &timer, 0.25),
            PoseStep::Before { enter: (0.75, 7.5) }
        );
        match follower_pose_step(1.25, &timer, 0.0) {
            PoseStep::Crossfade {
                enter: Some((w, at)),
                transition: (p, d),
            } => {
                assert!((w - 0.5).abs() < 1e-6 && (p - 0.5).abs() < 1e-6, "{w} {p}");
                assert_eq!((at, d), (8.25, 0.25));
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            follower_pose_step(1.5, &timer, 0.0),
            PoseStep::Crossfade {
                enter: Some((0.0, _)),
                transition: (1.0, _)
            }
        ));
        assert!(matches!(
            follower_pose_step(2.0, &timer, 0.0),
            PoseStep::Crossfade {
                enter: None,
                transition: (1.0, _)
            }
        ));
        assert_eq!(
            follower_pose_step(5.0, &timer, 0.25),
            PoseStep::Idle { idle: (0.75, 4.0) },
            "(t - length - start) * rate, the entering clip zeroing the offset"
        );
        // With no transition the loop plays at once, its offset kept, the blend's rest clamped at 0.
        let still = PoseTimer {
            transition: false,
            entering: false,
            ..timer
        };
        assert_eq!(
            follower_pose_step(1.5, &still, 1.5),
            PoseStep::Idle { idle: (0.0, 4.0) }
        );
    }

    /// `UpdatePoseTransition` (0x007CE490): the participant's record gives the pose before and the loop's offset and takes this
    /// actor's pose; another pose before names the entering and transition clips and zeroes the record's time; the same one, or
    /// none, zeroes the transition's start; a stripped follower (+0x4DF) keeps the record's part only.
    #[test]
    fn update_pose_transition_0x007ce490_carries_the_pose_from_line_to_line() {
        /// Fixture: the poses.
        const POSE: i32 = 4;
        const BEFORE: i32 = 2;
        let constructed = PoseTimer::constructed(Some(POSE), None, 1.5, 0.75);
        let mut record = PoseRecord {
            pose: BEFORE,
            time: 3.25,
        };
        let mut timer = constructed;
        timer.update_pose_transition(Some(&mut record));
        assert_eq!((timer.previous, timer.offset, timer.start), (Some(BEFORE), 3.25, 1.5));
        assert!(timer.entering && timer.transition);
        assert_eq!(timer.entering_clip().as_deref(), Some("pose_2"));
        assert_eq!(timer.transition_clip().as_deref(), Some("transition_2_4"));
        assert_eq!(record, PoseRecord { pose: POSE, time: 0.0 });
        // The next line in the same pose: no transition, the start zeroed, the record's time kept as the offset.
        record.time = 6.0;
        let mut same = constructed;
        same.update_pose_transition(Some(&mut record));
        assert_eq!((same.previous, same.offset, same.start), (Some(POSE), 6.0, 0.0));
        assert!(!same.entering && !same.transition && same.transition_clip().is_none());
        assert_eq!(record.time, 6.0);
        // No record and no pose before (a script's cut): the start zeroed, nothing named.
        let mut alone = constructed;
        alone.update_pose_transition(None);
        assert_eq!((alone.previous, alone.start, alone.offset), (None, 0.0, 0.0));
        assert!(!alone.transition);
        // A record of -1 leaves the file's pose before.
        let mut fresh = PoseRecord::default();
        let mut from_file = PoseTimer::constructed(Some(POSE), Some(BEFORE), 1.5, 0.75);
        from_file.update_pose_transition(Some(&mut fresh));
        assert_eq!((from_file.previous, from_file.transition), (Some(BEFORE), true));
        // Stripped: the record's part only.
        let mut record = PoseRecord {
            pose: BEFORE,
            time: 2.0,
        };
        let mut stripped = constructed;
        stripped.strip();
        stripped.update_pose_transition(Some(&mut record));
        assert_eq!(
            (stripped.previous, stripped.offset, stripped.rate, stripped.start),
            (Some(BEFORE), 2.0, 1.0, 0.0)
        );
        assert!(!stripped.transition && !stripped.entering && stripped.pose.is_none());
        assert_eq!(record, PoseRecord { pose: -1, time: 2.0 });
    }

    /// `UpdateFollowerAniHack` (0x007D6140): the loop's first play sets +0x15E and +0x161 and later ones clear them; that first
    /// play resets the look-at to neutral (and sets +0x15F) only with no transition named, another pose before and a look-at;
    /// the transition sets +0x15E; before it nothing is touched.
    #[test]
    fn update_follower_ani_hack_0x007d6140_leaves_the_look_at_flags() {
        let still = PoseTimer {
            pose: Some(4),
            previous: Some(2),
            rate: 1.0,
            ..PoseTimer::default()
        };
        let mut r = Realign::default();
        assert!(follower_realign(0.0, &still, false, true, &mut r));
        assert!(r.offset && r.start && r.skip_test);
        let mut r = Realign {
            offset: true,
            start: true,
            ..Realign::default()
        };
        assert!(!follower_realign(0.5, &still, true, true, &mut r));
        assert!(!r.offset && !r.start && !r.skip_test);
        let same = PoseTimer {
            previous: Some(4),
            ..still
        };
        assert!(!follower_realign(0.0, &same, false, true, &mut Realign::default()));
        assert!(!follower_realign(0.0, &still, false, false, &mut Realign::default()));
        let timer = transition_timer(1.0, 2.0, 1.0, 0.0);
        let mut r = Realign::default();
        assert!(!follower_realign(0.5, &timer, false, true, &mut r));
        assert_eq!(r, Realign::default());
        assert!(!follower_realign(1.5, &timer, false, true, &mut r));
        assert!(r.offset && !r.start);
    }

    #[test]
    fn the_hack_keeps_exact_clips_and_prefixes_and_strips_a_humanoid_pose_from_a_creature_that_plays_none() {
        let mut hack = AniHack::default();
        hack.add("cs*");
        hack.add("MH.dg_tk_up");
        assert!(hack.keeps("mh.dg_tk_up.ani"));
        // The exact list compares as it is, and a prefix in any case.
        assert!(!hack.keeps("MH.dg_tk_up.ani"));
        assert!(hack.keeps("CS_shale.awaken.ani"));
        assert!(!hack.keeps("mh.po_body_01.ani"));
        assert!(!hack.keeps("c"));
        assert!(strips_with_no_entry(true, true, Some(false)));
        assert!(!strips_with_no_entry(true, true, Some(true)));
        assert!(!strips_with_no_entry(true, true, None));
        assert!(!strips_with_no_entry(false, true, Some(false)));
        assert!(!strips_with_no_entry(true, false, Some(false)));
    }

    /// Fixture: a table 289 entry keeping `exact` (its AllowedList name), any clip under `prefix*`, and idling on `idle`.
    fn hack_entry(exact: &str, prefix: &str, idle: &str) -> AniHack {
        let mut entry = AniHack::default();
        entry.add(exact);
        entry.add(&format!("{prefix}*"));
        entry.idle = idle.to_owned();
        entry
    }

    /// Fixture: the actions' clips as `apply_follower_ani_hack` takes them, None for an action that is not an animation.
    fn clips(list: &[Option<&str>]) -> Vec<Option<String>> {
        list.iter().map(|c| c.map(str::to_owned)).collect()
    }

    /// `ApplyFollowerAniHack` (0x007E33C0): an entry found (0x007E3403) strips the actor whatever its pose flags.
    #[test]
    fn apply_follower_ani_hack_0x007e33c0_strips_an_actor_with_an_entry_whatever_its_pose() {
        let entry = hack_entry("a", "b", "idle");
        let applied = apply_follower_ani_hack(Some(&entry), false, false, None, clips(&[Some("x.ani")]));
        assert_eq!(applied.map(|h| h.removed), Some(vec![true]));
    }

    /// `ApplyFollowerAniHack` (0x007E33C0): with no entry, only an actor with a pose (+0x450), PoseHumanoid (+0x451) and an
    /// appearance whose PlayHumanoidAnimations is clear is stripped (0x007E340E-0x007E3456); else nothing changes.
    #[test]
    fn apply_follower_ani_hack_0x007e33c0_strips_with_no_entry_only_a_humanoid_pose_that_plays_none() {
        let list = || clips(&[Some("x.ani")]);
        assert!(apply_follower_ani_hack(None, true, true, Some(false), list()).is_some());
        assert_eq!(apply_follower_ani_hack(None, false, true, Some(false), list()), None);
        assert_eq!(apply_follower_ani_hack(None, true, false, Some(false), list()), None);
        assert_eq!(
            apply_follower_ani_hack(None, true, true, None, list()),
            None,
            "no appearance (-1)"
        );
        assert_eq!(apply_follower_ani_hack(None, true, true, Some(true), list()), None);
    }

    /// `ApplyFollowerAniHack` (0x007E33C0): with no entry, every animation action (type 4, 0x007E34B6) is removed
    /// (0x007E34ED to `RemoveAt` 0x007E35E6), and no action of another type.
    #[test]
    fn apply_follower_ani_hack_0x007e33c0_with_no_entry_removes_every_animation() {
        let applied = apply_follower_ani_hack(
            None,
            true,
            true,
            Some(false),
            clips(&[Some("a.ani"), None, Some("cs_b.ani")]),
        );
        assert_eq!(applied.unwrap().removed, vec![true, false, true]);
    }

    /// `ApplyFollowerAniHack` (0x007E33C0): an entry keeps an animation whose clip is exactly an allowed name, lower-cased with
    /// `.ani` (`StringList::Contains` 0x004C5B30 at 0x007E34FA, a case-sensitive compare).
    #[test]
    fn apply_follower_ani_hack_0x007e33c0_keeps_an_exact_allowed_clip() {
        let entry = hack_entry("MH.Wave", "zz", "idle");
        let applied = apply_follower_ani_hack(
            Some(&entry),
            false,
            false,
            None,
            clips(&[Some("mh.wave.ani"), Some("MH.Wave.ani"), Some("mh.wave")]),
        );
        assert_eq!(applied.unwrap().removed, vec![false, true, true]);
    }

    /// `ApplyFollowerAniHack` (0x007E33C0): an entry keeps an animation whose clip begins with one of its prefixes in any case
    /// (`substr` + `EqualsNoCase` 0x004C0A50, 0x007E3581-0x007E3596); a clip shorter than the prefix does not match (0x007E3574),
    /// nor one holding it further in.
    #[test]
    fn apply_follower_ani_hack_0x007e33c0_keeps_a_clip_under_a_prefix_in_any_case() {
        let entry = hack_entry("zz", "cs_", "idle");
        let applied = apply_follower_ani_hack(
            Some(&entry),
            false,
            false,
            None,
            clips(&[Some("CS_shale.ani"), Some("cs"), Some("x_cs_a.ani")]),
        );
        assert_eq!(applied.unwrap().removed, vec![false, true, true]);
    }

    /// `ApplyFollowerAniHack` (0x007E33C0): with an entry, every other animation is removed (0x007E35DB to `RemoveAt`), and the
    /// actions of other types and the kept ones stay, in their order.
    #[test]
    fn apply_follower_ani_hack_0x007e33c0_with_an_entry_removes_the_rest_of_the_animations() {
        let entry = hack_entry("wave", "cs_", "idle");
        let applied = apply_follower_ani_hack(
            Some(&entry),
            false,
            false,
            None,
            clips(&[
                Some("other.ani"),
                None,
                Some("cs_a.ani"),
                Some("wave.ani"),
                Some("more.ani"),
            ]),
        );
        assert_eq!(applied.unwrap().removed, vec![true, false, false, false, true]);
    }

    /// `ApplyFollowerAniHack` (0x007E33C0): the stripped actor's loop (+0x478) is its entry's IdleAnimation, else `pause`
    /// (0x00B23674, 0x007E361D-0x007E3647).
    #[test]
    fn apply_follower_ani_hack_0x007e33c0_plays_the_entry_idle_else_pause() {
        let entry = hack_entry("a", "b", "fidget");
        let with = apply_follower_ani_hack(Some(&entry), false, false, None, clips(&[]));
        assert_eq!(with.unwrap().idle, "fidget");
        let without = apply_follower_ani_hack(None, true, true, Some(false), clips(&[]));
        assert_eq!(without.unwrap().idle, FOLLOWER_ANI_HACK_DEFAULT_IDLE);
    }

    /// Fixture: a pose timer mid-transition, every field set.
    fn posed_timer() -> PoseTimer {
        PoseTimer {
            pose: Some(4),
            previous: Some(2),
            start: 1.5,
            length: 2.0,
            rate: 0.5,
            offset: 3.0,
            entering: true,
            transition: true,
            stripped: false,
        }
    }

    /// `ApplyFollowerAniHack` (0x007E33C0): a stripped actor has no pose and none before (+0x454, +0x458 = -1, 0x007E360C,
    /// 0x007E3612), and its entering and transition clips are emptied (0x007E366B, 0x007E367B).
    #[test]
    fn apply_follower_ani_hack_0x007e33c0_clears_the_poses_and_the_clips() {
        let mut timer = posed_timer();
        timer.strip();
        assert_eq!((timer.pose, timer.previous), (None, None));
        assert_eq!((timer.entering_clip(), timer.transition_clip()), (None, None));
    }

    /// `ApplyFollowerAniHack` (0x007E33C0): the length (+0x4D0) and start (+0x4D8) are 0 and the rate (+0x4D4) 1.0, whatever the
    /// file's PoseSpeed (0x007E3680-0x007E3690).
    #[test]
    fn apply_follower_ani_hack_0x007e33c0_zeroes_the_length_and_start_and_plays_at_rate_one() {
        let mut timer = posed_timer();
        timer.strip();
        assert_eq!((timer.length, timer.start, timer.rate), (0.0, 0.0, HACKED_POSE_RATE));
    }

    /// `ApplyFollowerAniHack` (0x007E33C0) sets +0x4DF (0x007E345C), so the bind's `UpdatePoseTransition` (0x007CE490, the test
    /// at 0x007CE4E4) names no entering or transition clip and leaves the length, the start and the record's time, even
    /// where the record's pose differs.
    #[test]
    fn apply_follower_ani_hack_0x007e33c0_marks_the_actor_so_the_bind_names_no_transition() {
        let mut timer = posed_timer();
        timer.strip();
        assert!(timer.stripped);
        let mut record = PoseRecord { pose: 7, time: 5.0 };
        timer.update_pose_transition(Some(&mut record));
        assert!(!timer.entering && !timer.transition);
        assert_eq!((timer.length, timer.start), (0.0, 0.0));
        assert_eq!(record, PoseRecord { pose: -1, time: 5.0 });
    }

    /// `ApplyFollowerAniHack` (0x007E33C0) does not write the loop's offset (+0x4CC): the participant's last loop time stands.
    #[test]
    fn apply_follower_ani_hack_0x007e33c0_keeps_the_loop_offset() {
        let mut timer = posed_timer();
        timer.strip();
        assert_eq!(timer.offset, 3.0);
    }

    /// `CutscenePlayer::Update` (0x007E3D30), state 2: a cut with a movie of its own (+0x138 not 0, 0x007E421A) hands it to
    /// `ForScript_PlayMovie` with ".bik" appended (0x00B235F8, 0x007E424D): queued, the OnMovie ducking played and the movie
    /// mode filed unforced and its not-finished byte set; the player goes to state 7 (0x007E4243) and that update, with no
    /// step made, answers true (0x007E44F5).
    #[test]
    fn update_0x007e3d30_a_cut_with_its_own_movie_asks_for_it_and_answers_true() {
        let mut ending = false;
        let mut interface = crate::gui::Interface::default();
        let before = interface.game_mode;
        assert_eq!(update_cut_movie("intro", &mut ending, &mut interface), Some(true));
        assert!(ending, "state 7");
        assert_eq!(interface.movies, vec![format!("intro{MOVIE_EXTENSION}")]);
        assert!(interface.movie.active);
        assert!(interface.mode_request_waiting());
        assert_eq!(interface.game_mode, before, "filed, not switched");
        assert!(
            interface
                .sounds
                .contains(&crate::gui::sound::SoundRequest::Engine(crate::audio::ON_MOVIE))
        );
    }

    /// `CutscenePlayer::Update` (0x007E3D30): the cut's own movie always takes ".bik" (`operator+` at 0x007E424D), even where its
    /// name holds a '.', unlike a movie action's ([`action_play_movie`]).
    #[test]
    fn update_0x007e3d30_appends_bik_to_the_cut_movie_whatever_its_name() {
        let mut ending = false;
        let mut interface = crate::gui::Interface::default();
        update_cut_movie("intro.bik", &mut ending, &mut interface);
        assert_eq!(interface.movies, vec![format!("intro.bik{MOVIE_EXTENSION}")]);
        assert_eq!(action_play_movie("intro.bik"), "intro.bik");
    }

    /// `CutscenePlayer::Update` (0x007E3D30): once its own movie was asked for, the player's later updates (state 7,
    /// 0x007E458F) do nothing: the movie is asked for once.
    #[test]
    fn update_0x007e3d30_asks_for_the_cut_movie_once() {
        let mut ending = false;
        let mut interface = crate::gui::Interface::default();
        update_cut_movie("intro", &mut ending, &mut interface);
        let asked = (interface.movies.clone(), interface.sounds.len());
        update_cut_movie("intro", &mut ending, &mut interface);
        update_cut_movie("intro", &mut ending, &mut interface);
        assert_eq!((interface.movies.clone(), interface.sounds.len()), asked);
        assert!(ending);
    }

    /// `CutscenePlayer::Update` (0x007E3D30): the state 7 its own movie sets (0x007E4243) is not the clock's end (+0x18, set
    /// only at 0x007E43AC): the clock is as it was, so a line's cut is not finished by it (`IsFinished` 0x007CD290 reads +0x18,
    /// and the dialogue mode ignores the update's answer, 0x0068DF79).
    #[test]
    fn update_0x007e3d30_the_cut_movie_does_not_end_the_clock() {
        let clock = Clock::new(30.0, 10.0);
        let mut ending = false;
        let mut interface = crate::gui::Interface::default();
        update_cut_movie("intro", &mut ending, &mut interface);
        update_cut_movie("intro", &mut ending, &mut interface);
        assert_eq!(clock, Clock::new(30.0, 10.0), "no step, no end");
        assert!(!crate::conversation::cutscene::player::is_finished(
            clock.ended,
            false,
            false
        ));
    }

    /// `CutscenePlayer::Update` (0x007E3D30): with no movie of its own (+0x138 0, 0x007E4221) nothing is queued, the state
    /// stays 3 (0x007E41D6) and the cut steps, every update.
    #[test]
    fn update_0x007e3d30_a_cut_with_no_movie_plays_on() {
        let mut ending = false;
        let mut interface = crate::gui::Interface::default();
        for _ in 0..3 {
            assert_eq!(update_cut_movie("", &mut ending, &mut interface), None);
        }
        assert!(!ending);
        assert!(interface.movies.is_empty() && interface.sounds.is_empty());
        assert!(!interface.movie.active && !interface.mode_request_waiting());
    }

    /// `CutscenePlayer::Update` (0x007E3D30): in state 7 the update makes no step and answers false (0x007E458F-0x007E45A7),
    /// from the update after the one that set it, which answers true (0x007E44D2, 0x007E44F5).
    #[test]
    fn update_0x007e3d30_answers_false_in_the_ending_state() {
        let mut ending = false;
        let mut interface = crate::gui::Interface::default();
        assert_eq!(update_cut_movie("intro", &mut ending, &mut interface), Some(true));
        assert_eq!(update_cut_movie("intro", &mut ending, &mut interface), Some(false));
        assert_eq!(update_cut_movie("intro", &mut ending, &mut interface), Some(false));
        // The state alone decides it, whatever the name.
        assert_eq!(update_cut_movie("", &mut true, &mut interface), Some(false));
    }

    /// `CutscenePlayer::Update` (0x007E3D30), state 3: the first update (warm-up 0) steps by none with `playAll` false and adds
    /// none of the frame's seconds (0x007E43CC-0x007E43F3).
    #[test]
    fn update_0x007e3d30_the_first_update_steps_by_none_and_adds_nothing() {
        let mut clock = Clock::new(30.0, 10.0);
        let step = clock.update(0.5);
        assert_eq!(
            step,
            ClockStep {
                dt: 0.0,
                play_all: false,
                reset: false
            }
        );
        assert_eq!((clock.acc, clock.t), (0.0, 0.0));
    }

    /// `CutscenePlayer::Update` (0x007E3D30), state 3: the second update (warm-up 1) steps by none with `playAll` true
    /// (0x007E42D9), and every later one adds the frame's seconds (0x007E42EB).
    #[test]
    fn update_0x007e3d30_the_second_update_adds_none_and_later_ones_add_the_frame() {
        let mut clock = Clock::new(10.0, 10.0);
        clock.update(0.5);
        let second = clock.update(0.5);
        assert_eq!((second.dt, second.play_all, clock.acc), (0.0, true, 0.0));
        clock.update(0.5);
        assert_eq!(clock.acc, 0.5);
        clock.update(0.25);
        assert_eq!(clock.acc, 0.75);
    }

    /// `CutscenePlayer::Update` (0x007E3D30), state 3: a seek target at or below the seconds is no seek (0x007E4306 taken), and
    /// the target is cleared all the same (0x007E437E), so a later update does not go back to it.
    #[test]
    fn update_0x007e3d30_a_target_behind_the_seconds_is_cleared_with_no_seek() {
        let mut clock = Clock::new(10.0, 10.0);
        clock.update(0.0);
        clock.update(0.0);
        clock.update(1.0);
        // The marker at 1.5 is ahead when asked for, and behind once the frame's seconds are added.
        assert!(clock.seek_to_next_skip_marker(&[1.5]));
        let step = clock.update(1.0);
        assert!(!step.reset && step.play_all);
        assert!((clock.acc - 2.0).abs() < 1e-6, "the seconds are not the target");
        // Cleared: the next update does not go back to it.
        let later = clock.update(0.1);
        assert!(!later.reset && later.play_all);
        assert!((clock.acc - 2.1).abs() < 1e-6);
    }

    /// `CutscenePlayer::Update` (0x007E3D30), state 3: the frame is `ftol(seconds * fps + 0.5)` (0x007E4389-0x007E4392, the
    /// half at 0x00AE70F8), so the nearest frame; the time shown is frame / fps, and the step's seconds are that time less the
    /// one before (0x007E43B0-0x007E43C7).
    #[test]
    fn update_0x007e3d30_shows_the_nearest_frame_and_steps_by_the_time_shown() {
        let mut clock = Clock::new(10.0, 10.0);
        clock.update(0.0);
        clock.update(0.0);
        let first = clock.update(0.14);
        assert!((clock.t - 0.1).abs() < 1e-6, "1.4 frames show frame 1");
        assert!((first.dt - 0.1).abs() < 1e-6);
        let second = clock.update(0.02);
        assert!((clock.t - 0.2).abs() < 1e-6, "1.6 frames show frame 2");
        assert!((second.dt - 0.1).abs() < 1e-6);
        let third = clock.update(0.0);
        assert_eq!(third.dt, 0.0, "the same frame steps by none");
    }
}

/// The category the crossing of the gads is made above (`UpdateBetweenCategories` 0x007D8610, `CMP EDI, 0x14` at 0x007D861F and
/// `CMP [EBP + 0xC], 0x14` at 0x007D862A): from 20 or below to over 20.
pub const CROSS_GAD_CATEGORY: i32 = 0x14;
/// The category the camera target's and the conversation offset's crossing is made at (`UpdateBetweenCategories` 0x007D8610, `CMP EDI, 0x32` at 0x007D8724 and
/// `CMP [EBP + 0xC], 0x32` at 0x007D872D): from below 50 to 50 or over.
pub const CROSS_OFFSET_CATEGORY: i32 = 0x32;
/// The `from` the first action is entered from (`local_2c = 0xffffffff`, the store at 0x007DA222).
pub const BEFORE_FIRST: i32 = -1;
/// The `to` the last is left to (`Advance` 0x007DA1E0, `PUSH 0x7fffffff` at 0x007DA4D4: the largest int).
pub const AFTER_LAST: i32 = i32::MAX;

/// Which crossings `UpdateBetweenCategories` makes between one action's category and the next's: (the gads' at 20, the offset's at
/// 50). `Advance` (0x007DA1E0) calls it before each action of the actor's list in the file's order, live or not, and once after
/// the last, so an unsorted list crosses more than once or not at all.
pub fn crossings(from: i32, to: i32) -> (bool, bool) {
    (
        from <= CROSS_GAD_CATEGORY && to > CROSS_GAD_CATEGORY,
        from < CROSS_OFFSET_CATEGORY && to >= CROSS_OFFSET_CATEGORY,
    )
}

/// The kinds whose action answers true to slot 0x18 (`Action::SkipWhenSeeking`: the base's vtable 0x00B231C8 answers false; these
/// four vtables, 0x00B232E0, 0x00B23608, 0x00B231F0 and 0x00B232B8, hold the function that answers true): `Advance` leaves their
/// Update out when it is called with its flag clear (0x007DA40F).
pub fn skips_when_seeking(kind: u8) -> bool {
    [
        ActionKind::AnimateFace,
        ActionKind::PlayMovie,
        ActionKind::Sound,
        ActionKind::SpeakLine,
    ]
    .iter()
    .any(|k| *k as u8 == kind)
}

/// Part of `Actor::UpdateBetweenCategories` (0x007D8610): category 50's re-aim of an actor at its camera target (0x007D8740..0x007D87F0): the unit
/// vector from the actor to the target in the stage's frame, its yaw (`Vector3::ToAngle`) and pitch (`Vector3::Elevation`), the roll
/// kept from the actor's own stage-local turn (`Quaternion::Roll`), all through `FromYawPitchRoll`. A target at the actor's place has
/// no direction (`Vector3::Normalized` of zero), which the angle functions read as they are.
pub fn camera_target_turn(own_local: Vec3, target_local: Vec3, turn_local: Quat) -> Quat {
    let Vec3 { x: ox, y: oy, z: oz } = own_local;
    let Vec3 { x: tx, y: ty, z: tz } = target_local;
    let way = Vec3::new(tx - ox, ty - oy, tz - oz).normalized();
    Quat::from_yaw_pitch_roll(way.to_angle(), way.elevation(), turn_local.roll())
}

/// What the look-at lifts count an actor's height from (the double at 0x00AF7EF0): the same 1.75 `GetHeight` (0x007CE5E0)
/// answers for an actor with no appearance record ([`DEFAULT_HEIGHT`], a float of its own).
pub const LOOK_AT_HEIGHT: f32 = 1.75;

/// An actor's height with no appearance record (the float at 0x00B0F44C, loaded by `GetHeight` at 0x007CE5ED).
pub const DEFAULT_HEIGHT: f32 = 1.75;

/// `EC::Cutscene::Actor::GetHeight` (0x007CE5E0): the height of the actor's appearance record (+0x64, 0x007CE5E9) where
/// `GetAppearanceRecord` (0x007CE5A0) finds one, else [`DEFAULT_HEIGHT`].
pub fn get_height(record_height: Option<f32>) -> f32 {
    record_height.unwrap_or(DEFAULT_HEIGHT)
}

/// One place a stage camera looks at, for [`look_at_lift`]: its ground delta (`GetGroundDelta` 0x007DC890) and the height of the actor
/// that jumped to it (`FindActorJumpedToPlaceAt` 0x007D0360 then `GetHeight`), none when no actor did.
#[derive(Clone, Copy, Debug)]
pub struct LookPlace {
    pub ground_delta: f32,
    pub actor_height: Option<f32>,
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
/// with [`set_stage_place`], this function's `RotateVector` and `ADDPS` (0x007DE2E3..0x007DE329). Its fourth lane (+0xAC,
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

/// Contracts of the cutscene player, through core's public API (the exe's address in each name).
#[cfg(test)]
mod cutscene_tests {
    use crate::conversation::cutscene::{
        ActionKind, Clock, HENCHMAN_TARGET, LOOK_AT_HEIGHT, LookPlace, action_speak_line_update, actor_dependencies,
        animate_face_starts, apply_henchman_actions, apply_look_at_height, bind_order, find_actor_by_id,
        make_active_camera, speak_line_starts, step_order, weapon_node_column,
    };
    use crate::math::Vec3;
    use crate::rendering::shadow_maps::{CREATED_REACHES, ShadowReach};

    /// `GetExtendedGadOrientation` (0x007D3A90): an extended entry turns the clips after it only if it sets ApplyFutureGads,
    /// and the later entry goes on the left, `entry x product`; an entry that does not still turns the actor itself.
    #[test]
    fn an_extended_turn_turns_later_clips_only_with_apply_future_gads_and_later_on_the_left() {
        use crate::math::{Quat, Vec3};
        let s = std::f32::consts::FRAC_1_SQRT_2;
        let entry = |turn: Vec3, future: bool| super::Extended {
            position: Vec3::ZERO,
            orientation: Quat::from_xyzw(turn.x * s, turn.y * s, turn.z * s, s),
            weight: None,
            future,
        };
        let yaw = entry(Vec3::Z, true); // 90 degrees about z
        let roll = entry(Vec3::X, true); // 90 degrees about x
        let v = Vec3::X;
        let close = |a: Vec3, b: Vec3| (a - b).length() < 1e-5;
        // Yaw then roll: roll x yaw, so yaw turns x to y, then roll turns y to z.
        assert!(close(
            super::get_extended_gad_orientation(&[yaw, roll]).rotate(v),
            Vec3::Z
        ));
        // Roll then yaw: yaw x roll: roll leaves x, then yaw turns it to y.
        assert!(close(
            super::get_extended_gad_orientation(&[roll, yaw]).rotate(v),
            Vec3::Y
        ));
        // An entry without ApplyFutureGads, or a blend one, is left out of the product.
        let yaw_without = super::Extended { future: false, ..yaw };
        assert!(close(
            super::get_extended_gad_orientation(&[yaw_without, roll]).rotate(v),
            Vec3::X
        ));
        let blended = super::Extended {
            weight: Some(0.5),
            ..yaw
        };
        assert!(close(
            super::get_extended_gad_orientation(&[blended]).rotate(v),
            Vec3::X
        ));
    }

    /// Fixture: a frame's seconds fed to the clock.
    const FRAME: f32 = 0.5;
    /// Fixture: no seconds.
    const NONE: f32 = 0.0;
    /// Fixture: the frames a second of the seek test's cut.
    const SEEK_FPS: f32 = 30.0;
    /// Fixture: the run time of the seek test's cut.
    const SEEK_RUN_TIME: f32 = 10.0;
    /// Fixture: the seek test's first skip marker.
    const FIRST_MARKER: f32 = 2.0;
    /// Fixture: the seek test's second skip marker.
    const SECOND_MARKER: f32 = 5.0;
    /// Fixture: the seek test's markers.
    const MARKERS: [f32; 2] = [FIRST_MARKER, SECOND_MARKER];
    /// Fixture: a short update's seconds.
    const SHORT: f32 = 0.1;

    /// CutscenePlayer::Update 0x007E3D30, state 3 (0x007E42A8 not taken): the warm-up count's switch (0x007E42C4, 0x007E42CD,
    /// 0x007E42D2): the first update steps by none (0x007E43CC), the second by none too (0x007E42D9), then the seconds add up
    /// (0x007E42EB) and the time shown is the nearest frame (0x007E438C). The clock ends at the last frame, the frames a second
    /// times the run time truncated (`CutscenePlayer::Load` 0x007E1B27), clamped there once (0x007E43A6); once ended no clamp is
    /// made (0x007E439F), so a cut held at its end (+0x110, 0x007E4418: no Skip once ended, 0x007E440F) runs on past its last
    /// frame.
    #[test]
    fn cutscene_player_update_runs_the_clock_past_the_end_once_ended() {
        let mut clock = Clock::new(30.0, 1.0);
        assert_eq!(clock.update(FRAME).dt, NONE, "the first update steps by none");
        assert_eq!(clock.update(FRAME).dt, NONE, "and the second");
        assert_eq!(clock.t, 0.0);
        let step = clock.update(FRAME).dt;
        assert!((clock.t - 0.5).abs() < 1e-6 && (step - 0.5).abs() < 1e-6);
        assert!(!clock.ended);
        clock.update(0.7);
        assert!(clock.ended, "at the last frame");
        assert!((clock.t - 1.0).abs() < 1e-6, "clamped to it the first time");
        clock.update(0.5);
        assert!(clock.t > 1.5, "once ended the time shown goes on past the last frame");
    }

    /// CutscenePlayer::Update 0x007E3D30, state 3: a seek target (+0x1B0, set by `SeekToNextSkipMarker` 0x007CF2E0 to the first marker
    /// the seconds have not reached, the FCOMPP at 0x007CF323) above the seconds once the frame's are added (0x007E4306 not taken) becomes them,
    /// the actors are reset and `Step` runs with `playAll` false; the target is cleared (0x007E436F), so the next update plays on.
    /// The first update never seeks (0x007E43CC), and a seek with no marker left answers false.
    #[test]
    fn cutscene_player_update_seeks_to_the_next_skip_marker() {
        let mut clock = Clock::new(SEEK_FPS, SEEK_RUN_TIME);
        assert!(clock.seek_to_next_skip_marker(&MARKERS));
        let first = clock.update(SHORT);
        assert!(
            !first.reset && !first.play_all,
            "the first update steps by none, playAll false"
        );
        let seek = clock.update(SHORT);
        assert!(
            seek.reset && !seek.play_all,
            "the second update goes to the marker, resetting"
        );
        assert!((clock.t - FIRST_MARKER).abs() < f32::EPSILON && (seek.dt - FIRST_MARKER).abs() < f32::EPSILON);
        let after = clock.update(FRAME);
        assert!(!after.reset && after.play_all, "the target is cleared");
        assert!(
            clock.seek_to_next_skip_marker(&MARKERS),
            "the marker past the seconds is the second"
        );
        clock.update(SHORT);
        assert!((clock.t - SECOND_MARKER).abs() < f32::EPSILON);
        assert!(!clock.seek_to_next_skip_marker(&MARKERS), "none left past the second");
    }

    /// `CutscenePlayer::SeekToNextSkipMarker` 0x007CF2E0: the first marker, in order, above the seconds (FCOMPP at 0x007CF323)
    /// is stored as the seek target (+0x1B0, 0x007CF351) and the answer is true (0x007CF357).
    #[test]
    fn seek_to_next_skip_marker_takes_the_first_marker_above_the_seconds() {
        let mut clock = Clock::new(SEEK_FPS, SEEK_RUN_TIME);
        clock.acc = 1.0;
        assert!(clock.seek_to_next_skip_marker(&MARKERS));
        assert_eq!(clock.seek_target, FIRST_MARKER);
        clock.acc = 3.0;
        assert!(clock.seek_to_next_skip_marker(&MARKERS));
        assert_eq!(clock.seek_target, SECOND_MARKER, "a marker passed is not a target");
    }

    /// `CutscenePlayer::SeekToNextSkipMarker` 0x007CF2E0: the test is strictly less-than (0x007CF323, TEST AH,5 / JNP), so a marker
    /// the seconds sit on is passed for the next.
    #[test]
    fn seek_to_next_skip_marker_passes_a_marker_equal_to_the_seconds() {
        let mut clock = Clock::new(SEEK_FPS, SEEK_RUN_TIME);
        clock.acc = FIRST_MARKER;
        assert!(clock.seek_to_next_skip_marker(&MARKERS));
        assert_eq!(clock.seek_target, SECOND_MARKER);
        clock.acc = SECOND_MARKER;
        assert!(
            !clock.seek_to_next_skip_marker(&MARKERS),
            "the last marker reached leaves none"
        );
    }

    /// `CutscenePlayer::SeekToNextSkipMarker` 0x007CF2E0: with no marker above the seconds, or none at all, the answer is false
    /// (0x007CF38C) and the seek target is not written (the path from 0x007CF36D stores nothing).
    #[test]
    fn seek_to_next_skip_marker_with_none_left_answers_false_and_keeps_the_target() {
        let mut clock = Clock::new(SEEK_FPS, SEEK_RUN_TIME);
        assert!(!clock.seek_to_next_skip_marker(&[]), "no markers at all");
        assert_eq!(clock.seek_target, 0.0);
        clock.acc = 1.0;
        assert!(clock.seek_to_next_skip_marker(&MARKERS));
        clock.acc = 6.0;
        assert!(!clock.seek_to_next_skip_marker(&MARKERS));
        assert_eq!(clock.seek_target, FIRST_MARKER, "the earlier target stays");
    }

    /// CutscenePlayer::Load 0x007E1910 (0x007E1B27: `_ftol2_sse` of fps * run time): the last frame is truncated, not rounded, so a
    /// run time of 0.99 s at 30 frames a second ends at frame 29.
    #[test]
    fn cutscene_player_update_ends_at_the_truncated_last_frame() {
        let mut clock = Clock::new(30.0, 0.99);
        clock.update(0.0);
        clock.update(0.0);
        clock.update(0.97);
        assert!(clock.ended, "frame 29 (0.9667 s) is the last");
        assert!((clock.t - 29.0 / 30.0).abs() < 1e-6);
    }

    /// CutscenePlayer::Update 0x007E3D30: state 0 moves the `HENCHMAN ` actors to the end, in the order of their number
    /// (`MoveHenchmanActorsToEnd`, 0x007E3DD8), then the crust actors (`MoveCrustActorsToEnd`, 0x007E3DDF); state 1 binds in that
    /// order and then sorts the list (`SortActors`, 0x007E3F45): each actor after the actors it waits on (the one its camera aims at,
    /// its LinkToActor targets), the master first. Every step advances them in the sorted order, so the later actor's camera,
    /// subtitle and fog stand, and a linked actor follows its target's place of the same step.
    #[test]
    fn cutscene_player_update_orders_the_actors_before_any_step() {
        let tags: Vec<String> = ["a", "HENCHMAN 2", "HENCHMAN 1", "c", "m"]
            .iter()
            .map(|t| t.to_string())
            .collect();
        let bind = bind_order(&tags, &[false, false, false, true, false]);
        assert_eq!(
            bind,
            [0, 4, 2, 1, 3],
            "henchmen by number to the end, then the crust actor"
        );
        // Actor 0 is linked to actor 3 (id 13); actor 1's camera aims at actor 2 (id 12); actor 4 is the master.
        let ids = [10, 11, 12, 13, 14];
        let deps = actor_dependencies(
            &ids,
            &[None, Some(12), None, None, None],
            &[vec![13], vec![], vec![], vec![], vec![99]],
        );
        assert_eq!(
            deps,
            [vec![3], vec![2], vec![], vec![], vec![]],
            "an id no actor has adds nothing"
        );
        let step = step_order(&bind, &deps, &[false, false, false, false, true]);
        let at = |a: usize| step.iter().position(|&s| s == a).unwrap();
        assert_eq!(step[0], 4, "the master first");
        assert!(at(3) < at(0), "a linked actor after its target");
        assert!(at(2) < at(1), "a camera after the actor it aims at");
        assert_eq!(step.len(), 5);
    }

    /// `ActionDrawWeapon::AttachSlot` (0x007CFDB0) reads table 6 at the column its caller passes (GetInt at 0x007CFE29):
    /// `Update` (0x007D1210) and `Reset` (0x007D1260) pass slot 3's 0x48859B70 drawn or 0x7083F7D4 sheathed, slot 4's
    /// 0x9CC4A4AF or 0xA4C2C80B; the four are distinct, so neither hand nor state reads another's node.
    #[test]
    fn action_draw_weapon_attach_slot_0x007cfdb0_reads_the_column_of_its_hand_and_state() {
        let columns = [
            weapon_node_column(true, true),
            weapon_node_column(true, false),
            weapon_node_column(false, true),
            weapon_node_column(false, false),
        ];
        assert_eq!(columns, [0x4885_9B70, 0x7083_F7D4, 0x9CC4_A4AF, 0xA4C2_C80B]);
    }

    /// `ActionSpeakLine::Update` (0x007CF840): the text its first run hands `SetSubtitle` (CALL 0x007CFA94) is the line's
    /// (`LocString::GetText` of +0x70, 0x007CFA32), empty for a line with no string reference.
    #[test]
    fn action_speak_line_update_0x007cf840_gives_the_subtitle_the_lines_text() {
        assert_eq!(action_speak_line_update(321), Some(321));
        // No string reference: the empty text, which shows nothing in place of the line before.
        assert_eq!(action_speak_line_update(u32::MAX), None);
    }

    /// ActionSpeakLine::Update 0x007CF840 (0x007CF877..0x007CF8B1): the voice starts only at a run within 0.001 s of the action's
    /// start that follows one at or before it, and not while the cut seeks.
    #[test]
    fn action_speak_line_update_starts_the_voice_only_at_its_first_moment() {
        assert!(speak_line_starts(0.0, 0.033, false), "the run at the action's start");
        assert!(speak_line_starts(0.0005, 0.033, false), "within 0.001 s of it");
        assert!(!speak_line_starts(0.001, 0.033, false), "0.001 s in is too late");
        assert!(
            !speak_line_starts(0.2, 0.033, false),
            "a line first run later never sounds"
        );
        assert!(
            !speak_line_starts(0.0005, 0.0001, false),
            "the run before was already inside the action"
        );
        assert!(!speak_line_starts(0.0, 0.033, true), "while seeking it does not sound");
    }

    /// ActionAnimateFace::Update 0x007CE9A0 (0x007CE9B3, 0x007CE9C8, 0x007CE9DA): the face begins only at its first run, within
    /// 0.001 s of the action's start after a run at or before it, and not while the cut seeks; any later run takes the seek path,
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
        assert!(animate_face_starts(0.0, FRAME, false), "the run at the action's start");
        assert!(
            !animate_face_starts(LATE, FRAME, false),
            "a face first run later never plays"
        );
        assert!(
            !animate_face_starts(INSIDE, SHORT, false),
            "the run before was already inside it"
        );
        assert!(!animate_face_starts(0.0, FRAME, true), "not while seeking");
    }

    /// ActionAnimateFace::Update 0x007CE9A0: the window's edges. `local` is held as a float and compared as a double with
    /// 0.001 (FCOM at 0x007CE9A5, JP at 0x007CE9B3), so a local of 0.001 f32 (just above the double) is outside it; `local -
    /// dt` of exactly zero is inside it (TEST AH, 0x41 at 0x007CE9C5 takes equality as at or below), a hair above is not.
    #[test]
    fn action_animate_face_update_window_edges() {
        /// Fixture: a run inside the window.
        const INSIDE: f32 = 0.0009;
        assert!(
            !animate_face_starts(0.001, 0.001, false),
            "0.001 as a float is past the double 0.001"
        );
        assert!(
            animate_face_starts(INSIDE, INSIDE, false),
            "local - dt of zero is at the start"
        );
        assert!(
            !animate_face_starts(INSIDE, INSIDE / 2.0, false),
            "the run before already inside the action"
        );
        assert!(animate_face_starts(0.0, 0.0, false), "a run of no time at the start");
    }

    /// Actor::Advance 0x007DA1E0 calls UpdateBetweenCategories (0x007D8610) before each action with the category of the action before it
    /// (-1 for the first, 0x007DA2FF) and once after the last with 0x7FFFFFFF (0x007DA314): the gads' crossing is made going from 20
    /// or below to above 20 (`CMP [EBP + 0xc], 0x14` at 0x007D862A), the offset's from 49 or below to above 49 (`CMP [EBP + 0xc], 0x32` at 0x007D872D).
    #[test]
    fn actor_advance_crosses_the_gads_at_20_and_the_offset_at_50() {
        use crate::conversation::cutscene::{AFTER_LAST, BEFORE_FIRST, crossings};
        assert_eq!(crossings(BEFORE_FIRST, 20), (false, false));
        assert_eq!(crossings(20, 21), (true, false));
        assert_eq!(crossings(BEFORE_FIRST, 30), (true, false));
        assert_eq!(crossings(49, 50), (false, true));
        assert_eq!(crossings(10, 60), (true, true));
        assert_eq!(crossings(60, 70), (false, false));
        assert_eq!(crossings(20, AFTER_LAST), (true, true));
        assert_eq!(crossings(50, AFTER_LAST), (false, false), "past both already");
        // A list that runs back down crosses again (0x007DA354: every entry, live or not).
        assert_eq!(crossings(60, 10), (false, false));
        assert_eq!(crossings(10, 30), (true, false));
    }

    /// Actor::Advance 0x007DA40F: with the step's flag clear (a seek) the actions whose slot 0x18 answers true (0x00B232E0, 0x00B23608,
    /// 0x00B231F0, 0x00B232B8: AnimateFace, PlayMovie, Sound, SpeakLine) are not updated; the base's answers false.
    #[test]
    fn actor_advance_skips_the_four_kinds_that_skip_when_seeking() {
        use crate::conversation::cutscene::{ActionKind, skips_when_seeking};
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

    /// UpdateBetweenCategories 0x007D8740..0x007D87F0: an actor with a camera target is turned to face it in the stage's frame, yaw
    /// and pitch from the direction, its roll kept.
    #[test]
    fn update_between_categories_turns_an_actor_toward_its_camera_target() {
        use crate::conversation::cutscene::camera_target_turn;
        use crate::math::Quat;
        // Along +y: no yaw, no pitch.
        let turn = camera_target_turn(Vec3::ZERO, Vec3::new(0.0, 5.0, 0.0), Quat::IDENTITY);
        assert!(turn.rotate(Vec3::new(0.0, 1.0, 0.0)).y > 0.9999);
        // To -x the yaw is 90 degrees (the game's yaw 0 is +y, increasing toward -x).
        let turn = camera_target_turn(Vec3::new(1.0, 1.0, 1.0), Vec3::new(-4.0, 1.0, 1.0), Quat::IDENTITY);
        let forward = turn.rotate(Vec3::new(0.0, 1.0, 0.0));
        assert!(forward.x < -0.9999, "{forward:?}");
        // Up and away: the elevation of the direction, the roll of the old turn kept.
        let rolled = Quat::from_yaw_pitch_roll(0.0, 0.0, 30.0);
        let turn = camera_target_turn(Vec3::ZERO, Vec3::new(0.0, 1.0, 1.0), rolled);
        assert!((turn.pitch() - 45.0).abs() < 1e-3, "{}", turn.pitch());
        assert!((turn.roll() - 30.0).abs() < 1e-3, "{}", turn.roll());
    }

    /// ApplyLookAtHeight 0x007DE060 (0x007DE0A0..0x007DE1B7, the loop back): over the places an actor jumped to, each ground delta, and for type 1 the
    /// actor's height less 1.75, divided by their count; a place no actor jumped to counts for nothing; none at all adds 0.
    #[test]
    fn apply_look_at_height_averages_the_places_actors_jumped_to() {
        use crate::conversation::cutscene::{LookPlace, apply_look_at_height};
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

    /// GetHeight 0x007CE5E0 (FLD [EAX+0x64] at 0x007CE5E9): an actor with an appearance record has the record's height, as
    /// it is, whether above, below or at the default.
    #[test]
    fn get_height_0x007ce5e0_is_the_records_height() {
        use crate::conversation::cutscene::get_height;
        for h in [2.25, 1.0, 1.75, 0.0] {
            assert_eq!(get_height(Some(h)), h);
        }
    }

    /// GetHeight 0x007CE5E0 (FLD [0x00B0F44C] at 0x007CE5ED): an actor with no appearance record is 1.75 tall.
    #[test]
    fn get_height_0x007ce5e0_without_a_record_is_the_default() {
        use crate::conversation::cutscene::{DEFAULT_HEIGHT, get_height};
        assert_eq!(DEFAULT_HEIGHT, 1.75);
        assert_eq!(get_height(None), DEFAULT_HEIGHT);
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
        use crate::conversation::cutscene::{LookPlace, apply_look_at_height, get_height};
        let place = |record| LookPlace {
            ground_delta: 0.5,
            actor_height: Some(get_height(record)),
        };
        assert!((apply_look_at_height(1, &[place(None)]) - 0.5).abs() < 1e-6);
        assert!((apply_look_at_height(1, &[place(Some(2.25))]) - 1.0).abs() < 1e-6);
    }

    /// ApplyLookAtPitch 0x007DE220 scales the camera's height over its A place by the A actor's GetHeight over 1.75: an actor
    /// with no record scales it by one, so the camera rises by A's ground delta alone; one with a record of 3.5 doubles it.
    #[test]
    fn get_height_0x007ce5e0_an_actor_with_no_record_leaves_the_pitch_cameras_height_unscaled() {
        use crate::conversation::cutscene::{PitchPlaces, apply_look_at_pitch, get_height};
        use crate::math::{Quat, Vec3};
        let places = |record| PitchPlaces {
            height_a: get_height(record),
            ground_delta_a: 0.25,
            ground_delta_b: 0.0,
            height_b: get_height(None),
            place_a: Vec3::new(0.0, 0.0, 1.0),
            place_b: Vec3::new(0.0, 4.0, 1.0),
        };
        let at = Vec3::new(0.0, 0.0, 3.0);
        let (bare, _) = apply_look_at_pitch(at, Quat::IDENTITY, &places(None));
        assert!((bare.z - 3.25).abs() < 1e-6);
        let (tall, _) = apply_look_at_pitch(at, Quat::IDENTITY, &places(Some(3.5)));
        assert!((tall.z - 5.25).abs() < 1e-6);
    }

    /// FindActorJumpedToPlaceAt 0x007D0360: of the actors with a JumpToPlace (25) action of the tag begun by the time, the one whose
    /// action stops the latest; there is no test against the action's own stop.
    #[test]
    fn find_actor_jumped_to_place_at_takes_the_latest_stop_among_those_begun() {
        use crate::conversation::cutscene::find_actor_jumped_to_place_at;
        let jumps = vec![
            vec![("a", 0.0, 3.0)],
            vec![("a", 1.0, 9.0), ("b", 0.0, 99.0)],
            vec![("a", 5.0, 50.0)],
        ];
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", 2.0), Some(1));
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", 6.0), Some(2));
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", -1.0), None);
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "c", 6.0), None);
    }

    /// FindActorJumpedToPlaceAt 0x007D0360: the tag is matched exactly (std::operator== at 0x007D041A); a tag differing in case,
    /// by a space or as a prefix picks no actor.
    #[test]
    fn find_actor_jumped_to_place_at_matches_the_tag_exactly() {
        use crate::conversation::cutscene::find_actor_jumped_to_place_at;
        let jumps = vec![
            vec![("Place", 0.0, 4.0)],
            vec![("place ", 0.0, 5.0), ("Plac", 0.0, 6.0)],
        ];
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "Place", 1.0), Some(0));
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "place", 1.0), None);
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "Pla", 1.0), None);
    }

    /// FindActorJumpedToPlaceAt 0x007D0360: an action counts from its start on (start <= time, the FCOMPP at 0x007D042A takes
    /// equality), and still counts after its own stop; a start of NaN never counts.
    #[test]
    fn find_actor_jumped_to_place_at_counts_an_action_from_its_start_and_past_its_stop() {
        use crate::conversation::cutscene::find_actor_jumped_to_place_at;
        let jumps = vec![vec![("a", 2.0, 3.0)]];
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", 2.0), Some(0));
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", 1.5), None);
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", 100.0), Some(0));
        let nan = vec![vec![("a", f32::NAN, 3.0)]];
        assert_eq!(find_actor_jumped_to_place_at(&nan, "a", 100.0), None);
    }

    /// FindActorJumpedToPlaceAt 0x007D0360: the best stop starts at 0 (0x007D0363), so an action stopping before 0 never counts and
    /// one stopping at 0 does; a later stop replaces an earlier one whatever the list order.
    #[test]
    fn find_actor_jumped_to_place_at_takes_the_latest_stop_from_zero() {
        use crate::conversation::cutscene::find_actor_jumped_to_place_at;
        assert_eq!(
            find_actor_jumped_to_place_at(&[vec![("a", -5.0, -1.0)]], "a", 0.0),
            None
        );
        assert_eq!(
            find_actor_jumped_to_place_at(&[vec![("a", -5.0, 0.0)]], "a", 0.0),
            Some(0)
        );
        let jumps = vec![vec![("a", 0.0, 8.0)], vec![("a", 0.0, 2.0)]];
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", 1.0), Some(0));
    }

    /// FindActorJumpedToPlaceAt 0x007D0360: a stop equal to the best so far replaces it (best <= stop at 0x007D043A), so of tied
    /// actors the later in the list wins, and a later action of an earlier actor taking the tie back wins again.
    #[test]
    fn find_actor_jumped_to_place_at_gives_a_tie_to_the_later() {
        use crate::conversation::cutscene::find_actor_jumped_to_place_at;
        let jumps = vec![vec![("a", 0.0, 5.0)], vec![("a", 0.0, 5.0)], vec![("a", 0.0, 4.0)]];
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", 1.0), Some(1));
        let within = vec![
            vec![("a", 0.0, 5.0)],
            vec![("a", 0.0, 5.0)],
            vec![("b", 0.0, 9.0), ("a", 0.0, 5.0)],
        ];
        assert_eq!(find_actor_jumped_to_place_at(&within, "a", 1.0), Some(2));
    }

    /// FindActorJumpedToPlaceAt 0x007D0360: with no actor, or no action of the tag begun, it answers none (local_c starts null at
    /// 0x007D0371).
    #[test]
    fn find_actor_jumped_to_place_at_answers_none_when_nothing_counts() {
        use crate::conversation::cutscene::find_actor_jumped_to_place_at;
        assert_eq!(find_actor_jumped_to_place_at(&[], "a", 1.0), None);
        assert_eq!(find_actor_jumped_to_place_at(&[vec![], vec![]], "a", 1.0), None);
        assert_eq!(find_actor_jumped_to_place_at(&[vec![("a", 2.0, 9.0)]], "a", 1.0), None);
    }

    /// FindActorJumpedToPlaceAt 0x007D0360: the answer is the actor's position in the list it is given (the player's list at
    /// +0x1CC), an actor with no matching action keeping its place.
    #[test]
    fn find_actor_jumped_to_place_at_answers_the_position_in_the_list() {
        use crate::conversation::cutscene::find_actor_jumped_to_place_at;
        let jumps = vec![vec![], vec![("b", 0.0, 7.0)], vec![], vec![("a", 0.0, 1.0)]];
        assert_eq!(find_actor_jumped_to_place_at(&jumps, "a", 1.0), Some(3));
    }

    /// FindActorById 0x007D0470: the actor whose id (+0x1C, compared at 0x007D04BE) is the one asked for, by its position.
    #[test]
    fn find_actor_by_id_answers_the_actor_of_that_id() {
        let ids = [4, -3, 9, 0];
        assert_eq!(find_actor_by_id(&ids, 9), Some(2));
        assert_eq!(find_actor_by_id(&ids, -3), Some(1));
        assert_eq!(find_actor_by_id(&ids, 0), Some(3));
    }

    /// FindActorById 0x007D0470: the walk runs from the list's front and stops at the first match (0x007D04C1), so of actors
    /// sharing an id the first answers.
    #[test]
    fn find_actor_by_id_takes_the_first_of_a_shared_id() {
        let ids = [1, 6, 2, 6, 6];
        assert_eq!(find_actor_by_id(&ids, 6), Some(1));
    }

    /// FindActorById 0x007D0470: an id no actor has, or an empty list, answers none (0x007D04FB).
    #[test]
    fn find_actor_by_id_answers_none_for_an_id_no_actor_has() {
        assert_eq!(find_actor_by_id(&[1, 2, 3], 4), None);
        assert_eq!(find_actor_by_id(&[1, 2, 3], -1), None);
        assert_eq!(find_actor_by_id(&[], 1), None);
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
        use crate::conversation::cutscene::{PitchPlaces, apply_look_at_pitch};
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
    fn pitch_places() -> crate::conversation::cutscene::PitchPlaces {
        use crate::conversation::cutscene::LOOK_AT_HEIGHT;
        crate::conversation::cutscene::PitchPlaces {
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
        use crate::conversation::cutscene::{PitchPlaces, apply_look_at_pitch};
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
        use crate::conversation::cutscene::{LOOK_AT_HEIGHT, PitchPlaces, apply_look_at_pitch};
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
        use crate::conversation::cutscene::{PitchPlaces, apply_look_at_pitch, get_height};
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
        use crate::conversation::cutscene::{LOOK_AT_HEIGHT, PitchPlaces, apply_look_at_pitch};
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
        use crate::conversation::cutscene::{LOOK_AT_HEIGHT, PitchPlaces, apply_look_at_pitch};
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
        use crate::conversation::cutscene::{LOOK_AT_HEIGHT, PitchPlaces, apply_look_at_pitch};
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
        use crate::conversation::cutscene::{LOOK_AT_HEIGHT, PitchPlaces, apply_look_at_pitch};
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
        use crate::conversation::cutscene::apply_look_at_pitch;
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
        use crate::conversation::cutscene::{LOOK_AT_HEIGHT, PitchPlaces, apply_look_at_pitch};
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

    /// Fixture: an action of the henchman tests, its type byte, its head-tracking target and a tag to tell it from the others.
    #[derive(Clone, Debug, PartialEq)]
    struct Act {
        kind: u8,
        target: i32,
        tag: char,
    }

    /// Fixture: the type of an action that is neither an animation nor head-tracking.
    const OTHER_KIND: u8 = 23;
    /// Fixture: the henchman actor's id.
    const HENCHMAN_ID: i32 = 77;
    /// Fixture: a head-tracking target of any id but 0xEE6B2800.
    const OTHER_TARGET: i32 = 9;
    /// Fixture: the literal `ApplyHenchmanActions` compares a head-tracking target with.
    const COMPARED_LITERAL: u32 = 0xEE6B_2800;
    /// Fixture: the index of the henchman actor in the lists, and of another actor.
    const HENCHMAN: usize = 0;
    const BYSTANDER: usize = 1;
    /// Fixture: how close two floats are taken to be equal.
    const SLACK: f32 = 1e-4;

    fn act(kind: ActionKind, tag: char) -> Act {
        Act {
            kind: kind as u8,
            target: 0,
            tag,
        }
    }

    fn look(target: i32, tag: char) -> Act {
        Act {
            kind: ActionKind::Headtracking as u8,
            target,
            tag,
        }
    }

    fn apply(actors: &mut [Vec<Act>], henchman: usize, template: &[Act]) {
        apply_henchman_actions(actors, henchman, HENCHMAN_ID, template, |a| a.kind, |a| &mut a.target);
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

    /// 0x007DF1BC: each of the template's actions is added to the henchman, after the actions kept.
    #[test]
    fn apply_henchman_actions_adds_the_template_after_the_kept_actions() {
        let mut actors = vec![vec![act(ActionKind::PlayAnimation, 'a')], vec![]];
        apply(
            &mut actors,
            HENCHMAN,
            &[act(ActionKind::PlayAnimation, 'h'), act(ActionKind::SpeakLine, 'i')],
        );
        assert_eq!(
            actors[HENCHMAN].iter().map(|a| a.tag).collect::<Vec<_>>(),
            ['a', 'h', 'i'],
            "the template's animation is added after the strip, so it stays"
        );
        assert!(actors[BYSTANDER].is_empty());
    }

    /// 0x007DF2A8, 0x007DF2B1, 0x007DF2BB: a head-tracking action aimed at 0xEE6B2800 is removed from the henchman and aimed at its id on
    /// every other actor; other targets and other types stay; the template's own head-tracking action aimed at it is removed too (the
    /// walk follows the adding).
    #[test]
    fn apply_henchman_actions_retargets_the_henchman_target_to_the_henchman() {
        let mut other_kind = look(HENCHMAN_TARGET, 'd');
        other_kind.kind = OTHER_KIND;
        let mut actors = vec![
            vec![look(HENCHMAN_TARGET, 'a'), look(OTHER_TARGET, 'b')],
            vec![look(HENCHMAN_TARGET, 'c'), other_kind.clone(), look(OTHER_TARGET, 'e')],
        ];
        apply(&mut actors, HENCHMAN, &[look(HENCHMAN_TARGET, 'f')]);
        assert_eq!(actors[HENCHMAN], [look(OTHER_TARGET, 'b')]);
        assert_eq!(
            actors[BYSTANDER],
            [look(HENCHMAN_ID, 'c'), other_kind, look(OTHER_TARGET, 'e')]
        );
        assert_eq!(
            HENCHMAN_TARGET as u32, COMPARED_LITERAL,
            "the literal compared at 0x007DF2B1"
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

    /// 0x007DF2A4 and 0x007DF2AA must both match: a head-tracking action aimed elsewhere, and an action of another type holding
    /// 0xEE6B2800 where the target sits, are left as they are, on the henchman and on the others.
    #[test]
    fn apply_henchman_actions_0x007df120_needs_both_the_head_tracking_type_and_the_henchman_target() {
        let other_kind = Act {
            kind: ActionKind::Sound as u8,
            target: HENCHMAN_TARGET,
            tag: 'b',
        };
        let list = vec![look(OTHER_TARGET, 'a'), other_kind];
        let mut actors = vec![list.clone(), list.clone()];
        apply(&mut actors, HENCHMAN, &[]);
        assert_eq!(actors[HENCHMAN], list);
        assert_eq!(actors[BYSTANDER], list);
    }

    /// 0x007DF12E: no henchman actor, nothing is done.
    #[test]
    fn apply_henchman_actions_does_nothing_without_a_henchman_actor() {
        let mut actors = vec![vec![look(HENCHMAN_TARGET, 'a')]];
        apply(&mut actors, BYSTANDER, &[look(OTHER_TARGET, 'b')]);
        assert_eq!(actors, [vec![look(HENCHMAN_TARGET, 'a')]]);
    }

    /// Fixture: a shadow range of a cut.
    const RANGE: f32 = 12.0;

    /// CutscenePlayer::Load 0x007E219C and ShadowMaps::ResetMatrices 0x00452D1A: the cut's range squared becomes the far reach squared, and
    /// the old override is kept for the teardown, which leaves the far reach alone.
    #[test]
    fn cutscene_player_load_squares_the_shadow_range_into_the_far_reach() {
        let near = CREATED_REACHES.0;
        let mut reach = ShadowReach::default();
        let kept = reach.begin_cut(RANGE + near);
        reach.update(near);
        assert!((reach.update(near) - (RANGE + near)).abs() < SLACK);
        // The teardown puts back the override only: the far reach squared stays what the range made it (nothing in
        // ResetMatrices writes it back), until a level change stores another.
        reach.end_cut(kept);
        assert!((reach.update(near) - (RANGE + near)).abs() < SLACK);
        reach.set_detail_far(CREATED_REACHES.1);
        assert_eq!(reach.update(near), CREATED_REACHES.1);
    }

    /// `ReapplyCurrentAnimation` (0x00A5FDA0) after the ambient choice (`test al, 1` at 0x007F298A): a release that made the
    /// pause current reapplies the pause; one that handed the creature to its ambient behaviour reapplies the row it had (the
    /// row it plays now where that is not known); `ReplayEffectAnimation`'s row follows either way.
    #[test]
    fn a_release_reapplies_the_pause_or_the_row_it_had() {
        use crate::conversation::ReleaseShown;
        let pause_row = crate::game::performing::PAUSE_ROW;
        let pause = ReleaseShown {
            pause: true,
            replay: Some(3),
        };
        let ambient = ReleaseShown {
            pause: false,
            replay: None,
        };
        assert_eq!(super::release_rows(pause, Some(640), 7), [pause_row, 3]);
        assert_eq!(super::release_rows(ambient, Some(640), 7), [640]);
        assert_eq!(super::release_rows(ambient, None, 7), [7]);
    }

    /// `IsObjectBound` (0x007D061F..0x007D0636): an object whose id begins any one of the bind records is bound, the first,
    /// a middle or the last record alike.
    #[test]
    fn is_object_bound_0x007d05b0_finds_the_object_in_any_record() {
        let records = [3, 9, 14];
        assert!(super::is_object_bound(&records, 3));
        assert!(super::is_object_bound(&records, 9));
        assert!(super::is_object_bound(&records, 14));
    }

    /// 0x007D062D..0x007D0630: an object no bind record holds is not bound.
    #[test]
    fn is_object_bound_0x007d05b0_rejects_an_object_no_record_holds() {
        assert!(!super::is_object_bound(&[3, 9, 14], 4));
        assert!(!super::is_object_bound(&[3], 0));
    }

    /// 0x007D05C0 / 0x007D05E1: with no bind records nothing is bound, not even the empty record's id 0.
    #[test]
    fn is_object_bound_0x007d05b0_binds_nothing_without_records() {
        assert!(!super::is_object_bound(&[], 0));
        assert!(!super::is_object_bound(&[], 7));
    }
}

#[cfg(test)]
mod euler_tests {
    use super::*;

    /// `FromYawPitchRoll` (0x004EE200): the yaw about z, then the pitch about x, then the roll about y.
    #[test]
    fn euler_is_the_exes_yaw_pitch_roll() {
        let (yaw, pitch, roll) = (30.0f32, 20.0f32, 10.0f32);
        let by_axes = Quat::from_axis_angle(Vec3::Z, yaw.to_radians())
            * Quat::from_axis_angle(Vec3::X, pitch.to_radians())
            * Quat::from_axis_angle(Vec3::Y, roll.to_radians());
        let v = Vec3::new(1.0, 2.0, 3.0);
        let got = euler(yaw, pitch, roll).rotate(v);
        assert!((got - by_axes.rotate(v)).length() < 1e-5, "{got:?}");
    }

    /// `DispatchMappedCreatureAnimationSounds` (0x007CE560) dispatches a creature's clip sounds only for an actor mapped to
    /// one (+0x1C0 not -1 and `GetMappedCreature` non-null); a figure's are never heard.
    #[test]
    fn only_a_mapped_creatures_clip_sounds_are_dispatched() {
        assert!(dispatch_mapped_sounds(true, true));
        assert!(!dispatch_mapped_sounds(false, true));
    }

    /// The cut's player's +0x11B gates the dispatch: unset, even a mapped creature's clip sounds are not dispatched.
    #[test]
    fn the_players_flag_gates_the_dispatch() {
        assert!(!dispatch_mapped_sounds(true, false));
        assert!(!dispatch_mapped_sounds(false, false));
    }

    /// 0x007E20B2: the byte read for field 5012 defaults to 1, so a cut whose file has no such field fires its clips' events.
    #[test]
    fn load_0x007e1910_fires_clip_events_where_the_file_has_no_field() {
        assert!(load_fires_clip_events(None));
    }

    /// 0x007E20D0, 0x007E20DB: a byte of 0 clears the flag the constructor set.
    #[test]
    fn load_0x007e1910_a_zero_byte_stops_the_clip_events() {
        assert!(!load_fires_clip_events(Some(0)));
    }

    /// 0x007E20DB: `SETNZ`, so any byte but 0 sets the flag, not 1 alone.
    #[test]
    fn load_0x007e1910_any_other_byte_fires_the_clip_events() {
        assert!(load_fires_clip_events(Some(1)));
        assert!(load_fires_clip_events(Some(2)));
        assert!(load_fires_clip_events(Some(255)));
    }

    /// The flag Load stores at 0x007E20E1 is the one `DispatchMappedCreatureAnimationSounds` (0x007CE560) tests: a cut whose
    /// file writes 0 dispatches no clip sounds even for a mapped creature, and one without the field does.
    #[test]
    fn load_0x007e1910_a_cut_that_stops_its_events_silences_a_mapped_creature() {
        assert!(!dispatch_mapped_sounds(true, load_fires_clip_events(Some(0))));
        assert!(dispatch_mapped_sounds(true, load_fires_clip_events(None)));
        assert!(!dispatch_mapped_sounds(false, load_fires_clip_events(None)));
    }

    /// 0x007E1A14 to 0x007E1A2B: a cut that requires an area fails (state 6) where none is current.
    #[test]
    fn load_0x007e1910_fails_a_cut_that_requires_an_area_with_none_current() {
        assert_eq!(load_state(true, false), STATE_FAILED);
        assert_eq!(STATE_FAILED, 6);
    }

    /// 0x007E1A30: a cut that does not require an area loads with none current.
    #[test]
    fn load_0x007e1910_loads_a_cut_that_requires_no_area_with_none_current() {
        assert_eq!(load_state(false, false), STATE_LOADED);
    }

    /// 0x007E21DF: a cut that loads is left in state 0, whether or not it required the area that is current.
    #[test]
    fn load_0x007e1910_leaves_a_loaded_cut_in_state_zero() {
        assert_eq!(load_state(true, true), 0);
        assert_eq!(load_state(false, true), 0);
        assert_eq!(STATE_LOADED, 0);
    }

    /// 0x007E1AEB: the rate read defaults to 30 frames a second, so a file without one runs a second in 30 frames: frame 29
    /// is not the last, frame 30 is.
    #[test]
    fn load_0x007e1910_a_file_without_a_rate_runs_at_30_frames_a_second() {
        assert_eq!(DEFAULT_FPS, 30);
        let mut clock = Clock::new(DEFAULT_FPS as f32, 1.0);
        clock.update(0.0);
        clock.update(0.0);
        clock.update(0.96);
        assert!(!clock.ended, "frame 29 of 30");
        clock.update(0.04);
        assert!(clock.ended);
        assert!((clock.t - 1.0).abs() < 1e-6);
    }

    /// 0x007E1A94: the run time read defaults to 0, so the last frame is 0 and the clock ends on its first frame shown.
    #[test]
    fn load_0x007e1910_a_file_without_a_run_time_ends_at_frame_zero() {
        let mut clock = Clock::new(30.0, 0.0);
        clock.update(0.0);
        assert!(!clock.ended, "the first update shows no frame");
        clock.update(0.0);
        assert!(clock.ended);
        assert_eq!(clock.t, 0.0);
    }

    /// 0x007E1B27: the product is truncated toward zero, so 24 frames a second over 1.99 s end at frame 47 (47.76), not 48.
    #[test]
    fn load_0x007e1910_truncates_the_last_frame() {
        let mut clock = Clock::new(24.0, 1.99);
        clock.update(0.0);
        clock.update(0.0);
        clock.update(1.99);
        assert!(clock.ended);
        assert!((clock.t - 47.0 / 24.0).abs() < 1e-6);
    }

    fn stop_on_movie() -> crate::gui::sound::SoundRequest {
        crate::gui::sound::SoundRequest::Stop {
            event: crate::audio::ON_MOVIE.into(),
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

#[cfg(test)]
mod teardown_tests {
    use super::*;
    use crate::world::{ObjectType, World};

    /// A world with an area and one object of `kind` in it at `at` facing `facing`.
    fn one(kind: ObjectType, at: Vec3, facing: f32) -> (World, u32) {
        let mut w = World::default();
        let module = w.module();
        let area = w.add(ObjectType::Area, "area", "area", module, Vec3::ZERO);
        let o = w.add(kind, "o", "o", area, at);
        w.get_mut(o).unwrap().set_facing(facing);
        (w, o)
    }

    /// `CutscenePlayer::Teardown` (0x007E10A0): an object that is neither a creature (slot +0x10 null) nor a placeable (slot +0x24
    /// null) is passed by (the `JZ` at 0x007E1359 to 0x007E1714), whatever its record says; an id that is no object too.
    #[test]
    fn teardown_0x007e10a0_passes_by_an_object_neither_creature_nor_placeable() {
        for kind in [ObjectType::Item, ObjectType::Waypoint, ObjectType::Trigger] {
            let (w, o) = one(kind, Vec3::ZERO, 0.0);
            assert_eq!(teardown_place(&w, o, true, None), None, "{kind:?}");
            assert_eq!(teardown_place(&w, o, false, Some((Vec3::ZERO, 0.0))), None, "{kind:?}");
        }
        let (w, o) = one(ObjectType::Creature, Vec3::ZERO, 0.0);
        assert_eq!(teardown_place(&w, o + 1000, false, None), None);
    }

    /// 0x007E1381 and 0x007E138B: a placeable goes back to its bind place whatever the record's put-back byte (+0x38), even
    /// where it still stands exactly as bound; a creature goes back there when the byte is set, moved or not (0x007E1513).
    #[test]
    fn teardown_0x007e10a0_puts_back_a_placeable_always_and_a_creature_with_the_byte() {
        let at = Vec3::new(1.0, 2.0, 3.0);
        let (w, p) = one(ObjectType::Placeable, at, 90.0);
        let facing = w.get(p).unwrap().facing();
        for put_back in [false, true] {
            assert_eq!(
                teardown_place(&w, p, put_back, Some((at, facing))),
                Some(TeardownPlace::Bound)
            );
            assert_eq!(
                teardown_place(&w, p, put_back, Some((Vec3::ZERO, 0.0))),
                Some(TeardownPlace::Bound)
            );
        }
        let (w, c) = one(ObjectType::Creature, at, 90.0);
        let facing = w.get(c).unwrap().facing();
        assert_eq!(
            teardown_place(&w, c, true, Some((at, facing))),
            Some(TeardownPlace::Bound)
        );
        assert_eq!(
            teardown_place(&w, c, true, Some((Vec3::ZERO, 0.0))),
            Some(TeardownPlace::Bound)
        );
    }

    /// 0x007E13D5 and 0x007E13FC: a creature not put back whose place and orientation both exactly equal the record's goes to
    /// its stage end place (0x007E1402 on); with no record kept it is taken as unmoved.
    #[test]
    fn teardown_0x007e10a0_sends_an_unmoved_creature_to_the_stage() {
        let at = Vec3::new(1.0, 2.0, 3.0);
        let (w, c) = one(ObjectType::Creature, at, 45.0);
        let facing = w.get(c).unwrap().facing();
        assert_eq!(
            teardown_place(&w, c, false, Some((at, facing))),
            Some(TeardownPlace::Stage)
        );
        assert_eq!(teardown_place(&w, c, false, None), Some(TeardownPlace::Stage));
    }

    /// 0x007E142D..0x007E14A5: the stage end place is the stage's place plus FinalPos turned by the stage's orientation; the
    /// facing is the bearing of the forward axis (0, 1, 0) turned by stage x FinalOri with its z dropped, so a FinalOri pitched
    /// up adds nothing to it. On an identity stage the place is the stage's plus FinalPos and the facing FinalOri's own turn.
    #[test]
    fn teardown_0x007e10a0_stage_place_is_on_the_stage_and_its_facing_flat() {
        let quarter_z = Quat::from_xyzw(
            0.0,
            0.0,
            std::f32::consts::FRAC_1_SQRT_2,
            std::f32::consts::FRAC_1_SQRT_2,
        );
        let pitch = 30f32.to_radians() / 2.0;
        let pitched = Quat::from_xyzw(pitch.sin(), 0.0, 0.0, pitch.cos());
        let (at, facing) = teardown_stage_place(
            (Vec3::new(100.0, 0.0, 5.0), quarter_z),
            Vec3::new(10.0, 0.0, 2.0),
            pitched,
        );
        let want = Vec3::new(100.0, 10.0, 7.0);
        assert!((at.x - want.x).abs() < 1e-4 && (at.y - want.y).abs() < 1e-4 && (at.z - want.z).abs() < 1e-4);
        assert!((facing - 90.0).abs() < 1e-3, "{facing}");
        let (at, facing) = teardown_stage_place(
            (Vec3::new(1.0, 2.0, 3.0), Quat::IDENTITY),
            Vec3::new(10.0, 0.0, 0.0),
            quarter_z,
        );
        assert_eq!(at, Vec3::new(11.0, 2.0, 3.0));
        assert!((facing - 90.0).abs() < 1e-3, "{facing}");
    }

    /// `Vector3::Equals` (0x004D4EB0) of the place, then of the orientation: a difference in either leaves the creature where
    /// it stands now (`SetPosition` with its own place, 0x007E1503).
    #[test]
    fn teardown_0x007e10a0_leaves_a_moved_creature_where_it_stands() {
        let at = Vec3::new(1.0, 2.0, 3.0);
        let (w, c) = one(ObjectType::Creature, at, 45.0);
        let facing = w.get(c).unwrap().facing();
        let moved = Vec3::new(1.0, 2.0, 4.0);
        assert_eq!(
            teardown_place(&w, c, false, Some((moved, facing))),
            Some(TeardownPlace::Current),
            "place"
        );
        assert_eq!(
            teardown_place(&w, c, false, Some((at, facing + 10.0))),
            Some(TeardownPlace::Current),
            "orientation"
        );
    }
}
