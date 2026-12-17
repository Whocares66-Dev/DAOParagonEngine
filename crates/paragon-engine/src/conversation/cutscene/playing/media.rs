use super::adapter::plain_actors;
#[cfg(test)]
use super::adapter::step_times;
use crate::conversation::cutscene::CutsceneSound;
use crate::conversation::cutscene::{LineStart, ON_MOVIE_DUCKING, PLAY_MOVIE, Playing, SOUND};
use crate::vector::ToGlam;
use bevy::prelude::Vec3;
use paragon_core::conversation::cutscene::{self as rules, player::Started};
use paragon_formats::cutscene::{Action, Cutscene, Kind};
use paragon_formats::gff4::NULL;

/// The string id of a line an action speaks or whose face it plays (Text, 22), [`NULL`] for none and for an action of
/// another type.
pub(in super::super) fn line_text(x: &Action) -> u32 {
    let text = match &x.kind {
        Kind::SpeakLine(line) => line.text.as_ref(),
        Kind::AnimateFace(face) => face.text.as_ref(),
        _ => None,
    };
    text.map_or(NULL, |t| t.strref)
}

/// Whether a face's player moves the head (CutsceneActionSpeakLineFaHeadMove, 5564: its level, on for any byte but 0);
/// clear for an action of another type.
pub(in super::super) fn face_moves_head(x: &Action) -> bool {
    match &x.kind {
        Kind::SpeakLine(line) => line.face_level != 0,
        Kind::AnimateFace(face) => face.face_level != 0,
        _ => false,
    }
}

/// A spoken line's voice as `ActionSpeakLine::ActionSpeakLine` (0x007DC0D0) reads it: its line's string id ([`NULL`]
/// for none), optional inline text, its bank and its NoVOIngame (5565); none for an action of another type.
fn spoken(x: &Action) -> Option<(u32, Option<String>, &str, bool)> {
    match &x.kind {
        Kind::SpeakLine(line) => Some((
            line_text(x),
            line.text
                .as_ref()
                .and_then(|t| (!t.text.is_empty()).then(|| t.text.clone())),
            line.vo_bank.as_str(),
            line.no_vo_in_game,
        )),
        _ => None,
    }
}
/// Action indices in file order, for stopping every action of a given kind, started or not.
fn action_indices(cut: &Cutscene, kind: u8) -> impl Iterator<Item = (usize, usize)> + '_ {
    cut.actors.iter().enumerate().flat_map(move |(a, actor)| {
        actor
            .actions
            .iter()
            .enumerate()
            .filter(move |(_, x)| x.kind.number() == kind)
            .map(move |(n, _)| (a, n))
    })
}

impl Playing {
    /// Where an actor's sound emitter is (the game's coordinates; `Actor::SetModelPlace` 0x007CF450, core's
    /// `player::emitter_position`): the origin for no such actor.
    pub fn emitter_position(&self, actor: usize) -> Vec3 {
        let Some(acted) = self.actors.get(actor) else {
            return Vec3::ZERO;
        };
        rules::player::emitter_position(acted.position, acted.object.is_some(), acted.height).glam()
    }

    /// Which way an actor's sound emitter faces (the game's coordinates): its turn's +Y axis
    /// (`EC::Cutscene::Actor::SetOrientation` 0x007CDDE0 → `SetFromRotation` 0x007CD400), none before it has a turn.
    pub fn emitter_facing(&self, actor: usize) -> Option<Vec3> {
        let turn = self.actors.get(actor)?.orientation?;
        Some(turn.glam() * Vec3::Y)
    }

    /// Whether a speak-line action of this cut has a voice to ask for.
    pub(in super::super) fn has_voice_action(&self) -> bool {
        !self.no_voice
            && self.cut.actors.iter().flat_map(|a| &a.actions).any(|x| {
                spoken(x).is_some_and(|(text, _, bank, no_vo)| {
                    paragon_core::conversation::cutscene::actions::action_speak_line_voice(text, bank, no_vo)
                })
            })
    }
    /// The movies, spoken lines, sounds and faces whose start the time shown has reached, once each (core's
    /// `player::starts`, which has the rules), asked of the host's players here: a movie by its name, ".bik" appended
    /// to one with no "." (0x007DCF20), with its ducking event; a sound by its event's path, from its beginning; a
    /// line's voice by its bank and string reference, for the actor's bound creature, whose face moves with the line
    /// (face.rs).
    ///
    /// A sound lives with its action, to the cut's end, where the destructor (0x007D91A0) lets it play out (0x005BAF30,
    /// the project pinned until it ends) unless the player's +0x1B4 byte is set (0x007D9209), the "(Continue.)" flag
    /// [`Playing::shows_continue`] reads, which stops it ([`crate::conversation::cutscene::CutsceneSound::Release`]). A script cutscene's skip to its
    /// end sets that byte (0x00691E32), so its sounds stop as it is let go. `play_all` is the step's (`Step`'s `playAll`): clear, a seek's step or the cut's first, no
    /// sound starts (core's `player::starts`).
    pub(super) fn start_actions_at(&mut self, play_all: bool, times: &[f32], before: f32) {
        let plain = self.plain.get_or_insert_with(|| plain_actors(&self.cut, &self.actors));
        self.face_requests.clear();
        for start in rules::player::starts(plain, &self.step_order, times, before, play_all, &mut self.started) {
            match start {
                Started::Face(a, n) => self.face_requests.push((a, n)),
                Started::Movie(a, n) => {
                    if let Kind::PlayMovie { movie } = &self.cut.actors[a].actions[n].kind
                        && !movie.is_empty()
                    {
                        self.movie_requests.push(crate::ui::video::Request {
                            name: paragon_core::conversation::cutscene::actions::action_play_movie(movie),
                            origin: crate::ui::video::Origin::Cutscene,
                        });
                    }
                    // `ForScript_PlaySound("audio_categories/ducking/OnMovie", 0, 0, 0)` (CALL 0x007CE7F3).
                    self.engine_sounds.push(ON_MOVIE_DUCKING);
                }
                // Its own Stop at its length (slot +0xC, CALL at 0x007CE867).
                Started::MovieStopped(a, n) => {
                    paragon_core::conversation::cutscene::actions::action_play_movie_stop(
                        &mut self.movie_stops,
                        &mut self.started,
                        (a, n),
                    );
                }
                Started::Sound(a, n) => {
                    if let Kind::Sound { event } = &self.cut.actors[a].actions[n].kind
                        && !event.is_empty()
                    {
                        self.sound_requests.push(CutsceneSound::Play {
                            path: event.clone(),
                            actor: a,
                            action: n,
                        });
                    }
                }
                Started::SoundCurves(actor, action, time) => {
                    let values = self.cut.actors[actor].actions[action]
                        .curves
                        .iter()
                        .enumerate()
                        .filter(|(_, curve)| !curve.vertices.is_empty())
                        .map(|(i, curve)| (i, super::sampling::value_at(curve, time)))
                        .collect();
                    self.sound_requests
                        .push(CutsceneSound::Curves { actor, action, values });
                }
                Started::Line(a, n) => {
                    let (text, inline_text, bank, no_vo) =
                        spoken(&self.cut.actors[a].actions[n]).unwrap_or((NULL, None, "", false));
                    // An action with CutsceneActionSpeakLineNoVOIngame (5565, read into the action at 0x007DC2A7) skips
                    // the project load, the event and the face.
                    let voice =
                        paragon_core::conversation::cutscene::actions::action_speak_line_voice(text, bank, no_vo)
                            .then(|| (bank.to_owned(), text, self.actors[a].object));
                    // The line's first run hands its text to the cutscene mode (SetSubtitle, CALL 0x007CFA94).
                    self.line_starts.push(LineStart {
                        text: paragon_core::conversation::cutscene::actions::action_speak_line_update(text),
                        inline_text,
                        voice,
                        actor: a,
                    });
                }
            }
        }
    }

    #[cfg(test)]
    pub(in super::super) fn start_actions(&mut self, play_all: bool, before: f32, t: f32) {
        let times = step_times(&self.cut, &self.actors, before, t);
        self.start_actions_at(play_all, &times, before);
    }
    /// Part of `ActionPlayMovie::Stop` (0x007CE880) on every movie action of the cut, started or not, as a seek's
    /// `ResetActions` (0x007D0B20, slot +0xC) and the teardown's `Actor::Reset` (0x007D8920, slot +0x8:
    /// `ActionPlayMovie::Reset` 0x007CE920) run it:
    /// [`paragon_core::conversation::cutscene::actions::action_play_movie_stop`] for each.
    pub(in super::super) fn stop_movies(&mut self) {
        for index in action_indices(&self.cut, PLAY_MOVIE) {
            rules::actions::action_play_movie_stop(&mut self.movie_stops, &mut self.started, index);
        }
    }

    /// Part of `ActionSound::Stop` (0x007CD2D0) on every sound action of the cut, as a seek's `ResetActions`
    /// (0x007D0B20, slot +0xC) runs it: [`paragon_core::conversation::cutscene::actions::action_sound_stop`] for each;
    /// the instances themselves are stopped by the caller's [`crate::conversation::cutscene::CutsceneSound::StopAll`].
    pub(super) fn stop_sounds(&mut self) {
        for index in action_indices(&self.cut, SOUND) {
            rules::actions::action_sound_stop(&mut self.started, index);
        }
    }
}
