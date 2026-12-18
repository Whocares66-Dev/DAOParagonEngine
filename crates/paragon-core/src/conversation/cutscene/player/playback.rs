use crate::conversation::cutscene::actions::{self, ActionKind, MovieStep};
use crate::conversation::cutscene::{NEAR, step};
use std::collections::HashSet;

/// What a step's times start of a cut's actions ([`starts`]), each by its actor and its action.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Started {
    /// A face animation is asked for (`ActionAnimateFace::Update` 0x007CE9A0); the host marks it begun once the face
    /// plays.
    Face(usize, usize),
    /// A movie starts, with its ducking event (`ActionPlayMovie::Update` 0x007CE740).
    Movie(usize, usize),
    /// A started movie's run at or past its length stops it (its own Stop, slot 0xC at 0x007CE85E).
    MovieStopped(usize, usize),
    /// A sound starts, from its event's beginning (`ActionSound::Update` 0x007D3100).
    Sound(usize, usize),
    SoundCurves(usize, usize, f32),
    /// A spoken line starts (`ActionSpeakLine::Update`).
    Line(usize, usize),
}

/// The movies, spoken lines, sounds and face animations whose start the step's `times` in (`before`, `t`] have reached,
/// once each (`started` keeps which have), in a line's cut as in a script's, walking `times` outer and the player's
/// sorted `order` inner (`CutscenePlayer::Step` 0x007DD4C0 over +0x1CC, matching [`step::step_substeps`]). What a skip
/// passed over, to its stop, is not started.
///
/// A face (`ActionAnimateFace::Update` 0x007CE9A0) is asked for at a run in the first-run window
/// ([`crate::conversation::cutscene::actions::first_run_starts`]); the drive marks it begun (+0x60, 0x007CEA3E) only
/// once the face plays, so one that cannot play is asked again while the window holds: it is not put in `started` here.
///
/// A movie (`ActionPlayMovie::Update` 0x007CE740) is run at each of the step's times while the action is live
/// ([`crate::conversation::cutscene::actions::movie_step`]): the first run in its window (`tLocal < 0.001` and
/// `tLocal - dt <= 0`, 0x007CE795 and 0x007CE7AA) starts the movie and plays the OnMovie ducking event; started, a run
/// at or past its length stops it (its own Stop, slot 0xC at 0x007CE85E), which clears the started flag. A movie whose
/// window a seek passed over never starts.
///
/// A sound (ACSP) is started by `ActionSound::Update` (0x007D3100), run at each of the step's times while the action is
/// live: the first such run starts it (`SoundEventInstance::Start` at 0x007D32CB, its started byte +0x48 set from the
/// answer), wherever in the action that run falls, and no later run starts it again. It begins at its event's
/// beginning: the late start `SetPlaybackPositionMs((time - start) * 1000)` (0x007D32B7) is only on the path of the
/// player's state 5 (`CMP [ECX + 0x94], 5` at 0x007D325C), which the player never enters
/// ([`crate::conversation::cutscene::actions::action_play_movie_stop`]'s note on +0x99 bit 4). It is not stopped at the
/// action's stop but lives with the action, to the cut's end. A sound a jump's `ResetActions` stopped
/// ([`crate::conversation::cutscene::actions::action_sound_stop`]) starts again at the first frame's step after the
/// jump that finds it live, not in the jump's own.
///
/// A step whose `play_all` is clear (`Step`'s `playAll`: a jump to a skip marker's, 0x007E4379, and the cut's first,
/// 0x007E43F3) starts none of the four: `Actor::Advance` (0x007DA1E0) leaves out every action whose slot 0x18 answers
/// true ([`crate::conversation::cutscene::actor::skips_when_seeking`]: a face, a movie, a sound, a spoken line), so
/// none is run in that step, and a line, a face or a movie whose start the jump passed over is past its first-run
/// window at the next.
///
/// Not ported, of `ActionSound::Update`:
/// - the started byte's reset at a run in the action's first millisecond by a step that reached it
///   (0x007D31F5..0x007D3229), which acts only on a sound begun and ended: the clock never goes back, and a seek clears
///   the byte by `Stop`;
/// - a refused `Start` (0x007D32D1 stores its answer) asked again at the next run: the host's start answers nothing.
///
/// A spoken line sounds only by `ActionSpeakLine::Update`'s gate
/// ([`crate::conversation::cutscene::actions::first_run_starts`]) at one of the step's times: a line whose start the
/// steps passed over, as a seek does, never sounds.
pub fn starts(
    actors: &[step::Actor],
    order: &[usize],
    times: &[f32],
    before: f32,
    play_all: bool,
    started: &mut HashSet<(usize, usize)>,
) -> Vec<Started> {
    let mut out = Vec::new();
    if !play_all {
        return out;
    }
    // Each run's `dt` is the time since the run before it (the first has `before` before it). Walk `times` outer and
    // `order` inner to match `CutscenePlayer::Step` (0x007DD4C0), so later substeps and later actors in `order` stand.
    let mut previous = before;
    for &s in times {
        let dt = s - std::mem::replace(&mut previous, s);
        for &a in order {
            let Some(actor) = actors.get(a) else {
                continue;
            };
            for (n, x) in actor.actions.iter().enumerate() {
                if !crate::conversation::cutscene::actor::live(x.start, x.stop, s) {
                    continue;
                }
                let Some(kind) = ActionKind::from_number(x.kind_type) else {
                    continue;
                };
                match kind {
                    ActionKind::AnimateFace
                        if x.text != u32::MAX
                            && !started.contains(&(a, n))
                            && actions::first_run_starts(s - x.start, dt)
                            && !out.contains(&Started::Face(a, n)) =>
                    {
                        out.push(Started::Face(a, n));
                    }
                    ActionKind::PlayMovie => {
                        let begun = started.contains(&(a, n));
                        match actions::movie_step(begun, s - x.start, dt, x.stop - x.start) {
                            MovieStep::StartAndAdvance => {
                                started.insert((a, n));
                                out.push(Started::Movie(a, n));
                            }
                            MovieStep::Stop => {
                                started.remove(&(a, n));
                                out.push(Started::MovieStopped(a, n));
                            }
                            MovieStep::Advance => {}
                        }
                    }
                    // Not playing and not begun (0x007D3230..0x007D324D), at any run while live: started (0x007D32CB).
                    ActionKind::Sound => {
                        if started.insert((a, n)) {
                            out.push(Started::Sound(a, n));
                        }
                        if x.curves.iter().any(|c| !c.is_empty()) {
                            out.push(Started::SoundCurves(a, n, s));
                        }
                    }
                    ActionKind::SpeakLine
                        if !started.contains(&(a, n)) && actions::first_run_starts(s - x.start, dt) =>
                    {
                        started.insert((a, n));
                        out.push(Started::Line(a, n));
                    }
                    _ => {}
                }
            }
        }
    }
    out
}

/// How far short of an animation action's length its own time is capped (the double at 0x00AE7118, `FSUB` at 0x007DB4C5
/// in `AnimatedAction::Update` 0x007DB400).
const CLIP_END_SLACK: f32 = 0.001;

/// An animation action's weight and clip time at `t` (`AnimatedAction::Update` 0x007DB400), none where it does not
/// cover it ([`crate::conversation::cutscene::actor::covers`]): the clip is played at its speed (+0x48) times the
/// action's own time, capped at its length less [`CLIP_END_SLACK`], plus its offset (+0x4C), weighted by its curve 0
/// (`weight`, sampled only while covered) over [`step::WEIGHT_SCALE`]. An action linked to movement (`link`, its +0x6C,
/// and `distances`, +0xC4/+0xC8) has its time from the distances instead ([`linked_clip_time`]).
pub fn animation_weight(
    start: f32,
    stop: f32,
    speed: f32,
    start_offset: f32,
    (link, distances): (f32, &[f32]),
    weight: impl FnOnce() -> f32,
    t: f32,
) -> Option<(f32, f32)> {
    if !crate::conversation::cutscene::actor::covers(start, stop, t) {
        return None;
    }
    let time = animation_time(start, stop, speed, start_offset, (link, distances), t);
    Some(((weight() / step::WEIGHT_SCALE).clamp(0.0, 1.0), time))
}

/// Raw clip time for an animation update, including the final substep at the action's stop.
/// Unlike a rendered pose, the emitter sweep uses this time without wrapping or quantisation.
pub fn animation_time(
    start: f32,
    stop: f32,
    speed: f32,
    start_offset: f32,
    (link, distances): (f32, &[f32]),
    t: f32,
) -> f32 {
    let local = t - start;
    let end = stop - start - CLIP_END_SLACK;
    let capped = if local > end { end.max(0.0) } else { local };
    linked_clip_time(local, link, distances, start_offset).unwrap_or(speed * capped + start_offset)
}

/// `ActionPlayAnimation::Update` (0x007DB7D8): compare the single-precision clip clock with
/// the double in the .evt. An exact hit counts even on a zero-length step.
pub fn emitter_event_at(clip_time: f32, at: f64, dt: f32) -> bool {
    let past = f64::from(clip_time) - at;
    past == 0.0 || (past > 0.0 && past < f64::from(dt))
}

/// Weight and clip time for a recorded non-overlay clip held on the actor's animation tree after
/// its action window (e.g. a 0-length initial-pose action `start == stop == 0.0` kept until the
/// actor's first timed animation calls `RemoveAnimationsNotCovering`).
pub fn held_animation_weight(
    start: f32,
    stop: f32,
    speed: f32,
    start_offset: f32,
    (link, distances): (f32, &[f32]),
    weight: f32,
    t: f32,
) -> Option<(f32, f32)> {
    let t_clamped = t.clamp(start, stop.max(start));
    let time = animation_time(start, stop, speed, start_offset, (link, distances), t_clamped);
    let w = (weight / step::WEIGHT_SCALE).clamp(0.0, 1.0);
    (w > 0.0).then_some((w, time))
}

/// The time between a link's distance keys (the double at 0x00B23438, loaded at 0x007DB5C6 for the `FDIV` at
/// 0x007DB5CC): its bytes are 0x3FA11105E0000000, the float 0.033333 widened (0.03333299979567528), a little under 1/30
/// s, so the key index and the time past it drift from a thirtieth's as the action's time grows (at 60 s the key is
/// still 1800, 0.0006 s past it).
const LINK_KEY_STEP: f32 = 0.033_333;

/// The clip time of an animation action linked to movement (`ActionPlayAnimation::Update` 0x007DB400,
/// 0x007DB5AD-0x007DB642): where `link` (`CutsceneActionAnimLinkToMovement`, 5407, +0x6C) is above 0 (the `FCOMP` at
/// 0x007DB5AF; NaN is not), with `i` the action's own time `local` (uncapped, the argument at 0x007DB5BD) over
/// [`LINK_KEY_STEP`] cut toward zero (`_ftol2` 0x008E34F0) and `f = local - i * step` (0x007DB5E7-0x007DB5F3, a time in
/// seconds, not a fraction), the time is `link * ((1 - f) * key[i] + f * key[i + 1]) + start_offset`
/// (0x007DB61B-0x007DB642) of the distances (`CutsceneActionAnimLinkToMoveDist`, 5412). None where there is no link, so
/// the clock's time stands.
///
/// The exe reads the two keys with no test of the list's length (`Gff4::ReadFloat` 0x004EBD30 adds the offset to the
/// file's data, 0x007DB5F7, 0x007DB612): an `i` at or past the last key reads what follows the list in the file.
/// Paragon takes the last key there, and the clock's time for an empty list (inferred: what lies past the list is not
/// the action's).
pub fn linked_clip_time(local: f32, link: f32, distances: &[f32], start_offset: f32) -> Option<f32> {
    if link.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
        return None;
    }
    let last = distances.len().checked_sub(1)?;
    let i = (local / LINK_KEY_STEP) as i64;
    let f = local - i as f32 * LINK_KEY_STEP;
    let key = |n: i64| distances[usize::try_from(n).unwrap_or(0).min(last)];
    Some(link * ((1.0 - f) * key(i) + f * key(i + 1)) + start_offset)
}

/// Whether a frame buffer effect (AFBE) is in force at `t`: from its start to before its stop. The step updates each
/// action at its exact stop, where tLocal = stop - start removes it (0x007D47AF-0x007D47E0, 0x007D8B00).
pub fn frame_effect_live(start: f32, stop: f32, t: f32) -> bool {
    start - NEAR <= t && t < stop
}

/// Part of `CutscenePlayer::IsFinished` (0x007CD290): ended, and for a cut that plays until its voice completes
/// (+0x11C), with no line still speaking (+0xE8).
pub fn is_finished(ended: bool, play_until_vo: bool, speaking: bool) -> bool {
    ended && !(play_until_vo && speaking)
}

/// Whether the offer shows "(Continue.)" for an empty reply (+0x1B4, which OfferReplies sets to the line's NoVOIngame
/// and ShowResponses clears for a cut that does not wait on its voice).
pub fn shows_continue(no_voice: bool, play_until_vo: bool) -> bool {
    no_voice && play_until_vo
}

#[cfg(test)]
#[path = "playback_tests.rs"]
mod tests;
