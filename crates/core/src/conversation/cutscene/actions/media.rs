//! Playback and teardown for movie, sound, speech, and facial actions.

use super::first_run_starts;

/// Whether a spoken line asks for a voice at all (`ActionSpeakLine::ActionSpeakLine` 0x007DC0D0): not with its
/// NoVOIngame byte set (field 5565, the JNZ at 0x007DC2E3 past the event), not without a Text field (`text` none, JZ at
/// 0x007DC312: no event name built, so no instance at 0x007DC33D), and not without a bank, whose name
/// `<bank>/VO/<strref>` no event of the game resolves (`Resolve` false at 0x007DC383). The event the host then looks
/// for is [`crate::conversation::voice::build_voice_over_name`]'s.
pub fn action_speak_line_voice(text: u32, bank: &str, no_vo_in_game: bool) -> bool {
    !no_vo_in_game && action_speak_line_update(text).is_some() && !bank.is_empty()
}

/// `EC::Cutscene::Actor::ActionSpeakLine::Update` (0x007CF840): the subtitle a line's first run ([`first_run_starts`])
/// hands the cutscene's GUI (`GameModeCutscene::SetSubtitle` 0x00691FF0, CALL at 0x007CFA94), the line's string
/// reference; a line with none hands the empty text, which shows nothing in place of the line before. Only that run
/// sets it: a line run later, or one whose start a seek passed over, leaves the subtitle as it was. Set anew, the text
/// is shown even where the same line's was cleared before (`ClearSubtitle` 0x006920B0 only empties the GUI's text): the
/// host forgets that clearing.
///
/// Left to the host or out: a line cut's first run hands the same text to the conversation's GUI instead
/// (`GameModeDialog::SetNPCLine` 0x0068CED0, CALL 0x007CFAB7, mode 4), which the conversation's own view of its line
/// already shows (`ConversationView::line`); the log at 0x007CFABC is behind `Stub::ReturnFalse`; the face's seek at
/// 0x007CFB59 needs the player's state 5 while seeking, where the step leaves a spoken line out
/// ([`skips_when_seeking`](crate::conversation::cutscene::actor::skips_when_seeking)); with no movie capture
/// (`IsCapturingMovie` 0x0068CD60, CALL 0x007CF96F) the face is always handed the line's event.
pub fn action_speak_line_update(text: u32) -> Option<u32> {
    (text != u32::MAX).then_some(text)
}

/// The extension a movie action's name takes when it has none (the wide string at 0x00B235F8, PUSH at 0x007DCFBC).
pub const MOVIE_EXTENSION: &str = ".bik";

/// `EC::Cutscene::Actor::ActionPlayMovie::ActionPlayMovie` (0x007DCF20): the name a movie action's player is asked for,
/// from the file's field 5740 (0x166C, read at 0x007DCF8C..0x007DCFA8): as written where it holds a "." anywhere
/// (`find('.')` at 0x007DCFB3, `JGE` at 0x007DCFBA), else with [`MOVIE_EXTENSION`] appended (0x007DCFC8..0x007DCFD5).
/// The started byte (+0x44) begins clear (0x007DD031).
///
/// Left to the host: a name with no ":" is looked up among the folder sources (`ResolveFilePath` 0x004C5950, CALL at
/// 0x007DCFFF), the host's install lookup; outside the seeking state (player +0x94 not 5, 0x007DD00D) the graphics'
/// movie player (slot +0xC0) is handed the name ahead of the start (its slot 0, CALL at 0x007DD02D), which the host
/// does as the movie starts.
pub fn action_play_movie(movie: &str) -> String {
    if movie.contains('.') {
        movie.to_owned()
    } else {
        format!("{movie}{MOVIE_EXTENSION}")
    }
}

/// What `ActionPlayMovie::Update` (0x007CE740) does in a step (its state 5 branch, which does nothing, is never
/// entered): the first step at or before `dt` into the action ([`first_run_starts`]' window) starts the movie and the
/// OnMovie ducking sound; once started, a step at or past the action's length (`stop - start <= tLocal`) stops it and
/// goes no further; every other step moves the movie on to `tLocal`. The run that starts the movie falls through to the
/// advance (0x007CE809 -> 0x007CE80D), so it is moved on in the same run, never only started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovieStep {
    StartAndAdvance,
    Stop,
    Advance,
}

pub fn movie_step(started: bool, t_local: f32, dt: f32, length: f32) -> MovieStep {
    if !started {
        return if first_run_starts(t_local, dt) {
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
/// - `ActionPlayMovie::Update` (0x007CE740) at the movie's length (0x007CE867), for that action
///   ([`player::starts`](crate::conversation::cutscene::player::starts), which has cleared the byte within its own run
///   already);
/// - `Actor::ResetActions` (0x007D0B20, slot +0xC of every action) as the clock seeks to a skip marker
///   (`CutscenePlayer::Update` 0x007E3D30 in state 3, CALLs at 0x007E4354 and 0x007E4365, before the seek's `Step`),
///   for every movie action of the cut;
/// - `ActionPlayMovie::Reset` (0x007CE920, slot +0x8) from `Actor::Reset` (0x007D8920) at the cut's teardown
///   (`CutscenePlayer::Teardown` 0x007E10A0, the state set to 7 at 0x007E10E3 first), for every movie action.
///
/// Its test of the player's state against 5 (the JZ at 0x007CE8B6, which skips all of it) is not ported: the player
/// enters state 5 only with bit 4 of its +0x99 (0x007E3FA3), which none of its writers sets, and each caller above runs
/// in state 3 or 7.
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
/// (0x007D0B20) runs it on every action before the seek's step: its instance is stopped (`SoundEventInstance::Stop`,
/// CALL 0x005B9330: the host's) and its started byte (+0x48) cleared (0x007CD2E1: `action`, its actor and action, out
/// of the cut's `started`), so the sound's next live run
/// ([`player::starts`](crate::conversation::cutscene::player::starts), `ActionSound::Update` 0x007D3100) starts it
/// again from its beginning: a run of a frame's step after the seek, the seek's own step running none of it. An action
/// with no instance (no event path: the constructor 0x007DA670 makes none) is left as it is, and its update leaves at
/// its own test of the instance (`TEST ECX, ECX` at 0x007D3233, `JZ` at 0x007D3235) before the byte's compare at
/// 0x007D324A.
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

/// `EC::Cutscene::Actor::ActionAnimateFace::~ActionAnimateFace` (0x007D98D0), for every face action of a cut let go:
/// its actor's face player (`GetFacialAnimationPlayer` 0x007CE3A0), whatever face it plays, a voice's or the cut's, is
/// stopped (`StopAnimation`, slot 0x1C, CALL at 0x007D9932) with its first argument 0 and its second set where the
/// player's skipped byte (+0x119, [`skip`](crate::conversation::cutscene::cutscene_player::CutscenePlayer::skip)) is
/// clear (`SETZ` at 0x007D992A), so a voice attached to a playing face is stopped unless the cut was skipped past its
/// run time; then where the player's +0x1B4 byte (`stop_on_release`,
/// [`player::shows_continue`](crate::conversation::cutscene::player::shows_continue)) is set (0x007D9944) its fade is
/// cancelled. A second face action of the same actor finds the face stopped already and only sets the rest flag and
/// cancels again, which changes nothing.
///
/// Left: an actor with no face player (the JZ at 0x007D9913), which the app's face glue does nothing for; the face
/// resource handed back to the manager (slot 0x24, CALL at 0x007D995F), the app's face sets being cached for the run;
/// and the action's own storage (its begun byte at 0x007D9964, its three strings, `Action::~Action` at 0x007D9995),
/// which is dropped with the cut.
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
/// (`StopAnimation(false, !playedThrough)`, then `CancelFadeOut` where the player's +0x1B4 byte is set); then the
/// line's voice event, where it holds one, freed where +0x1B4 is set (a cut skipped to its end:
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
/// Where the player's +0x1B4 byte is set (`stop`, the "(Continue.)" flag,
/// [`player::shows_continue`](crate::conversation::cutscene::player::shows_continue); the JNZ at 0x007D9209) the
/// instance is destroyed (`~SoundEventInstance` 0x005BA350, which stops it with the event's fade): every sound is
/// answered. Where it is clear the instance is pinned (`PinProject(true)` 0x005BAF30: its +0xBE byte, by which
/// `SoundManager::Update` 0x005BD880 destroys it once it has stopped) and plays out with no owner: none is answered but
/// the host's loops.
///
/// `loops` is the host's, not the exe's: a pinned instance still playing is stopped by the manager only 3 s past the
/// maximum of its +0x20 parameter (0x005BD880), a parameter moving as the event plays, which the host's mixer has none
/// of; so a looping sound, which would not end, is stopped with its cut.
///
/// Left: the second null test of +0x28 (0x007D921A), the field tested at 0x007D91D4 and not written between; the
/// project `PinProject` loads (`SoundManager::LoadProject` at 0x005BAFF3), the host playing a cut's events from the
/// whole bank ([`crate::audio::sound_set`]'s `load_project`); the path's string (0x007D923D) and the base's destructor
/// (0x007D9040), which ownership does.
pub fn action_sound_destructor<T>(kept: &mut Vec<T>, stop: bool, loops: impl Fn(&T) -> bool) -> Vec<T> {
    let mut stopped = std::mem::take(kept); // CALL 0x007D91F4, MOV dword ptr [ESI + 0x28], 0x0 at 0x007D922E
    if !stop {
        stopped.retain(loops); // JNZ 0x007D9209 not taken: pinned (CALL 0x007D9210), left playing
    }
    stopped
}
