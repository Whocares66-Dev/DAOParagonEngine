//! The cutscene player (`CutscenePlayer`, 0x250 bytes): one `.cut` played against the world, for a script's cutscene
//! (in game mode 5, [`super::cutscene_mode`]) or for a conversation line's staged cut (in the dialogue mode). The same
//! player plays both; what differs is its holder: a script's cut ends at its last frame, a line's holds there until the
//! conversation lets it go.
//!
//! What happens, in order:
//! 1. Made: the resource must be a GFF V4.0 file, and a cut that requires an area needs one current ([`loads`]); a
//!    cut that fails gives no player at all.
//! 2. Bound: the host binds each actor to what it drives and hands the player a [`BindRecord`] for each world object
//!    ([`CutscenePlayer::bind`]), with whether the end puts the object back ([`CutscenePlayer::puts_back`]).
//! 3. Started ([`CutscenePlayer::start`]); the first update then hands the cut's own movie over in its place, or plays.
//! 4. Each update moves the [`Clock`] by the frame's seconds and answers the step the actors go through
//!    ([`CutscenePlayer::update`]); at the last frame a script's cut is over in the same update.
//! 5. A skip jumps to the next skip marker, or, with none left, ends the cut
//!    ([`CutscenePlayer::seek_to_next_skip_marker`], [`CutscenePlayer::skip`]).
//! 6. Torn down: each bound object, in the order bound, is placed where its record says ([`CutscenePlayer::end_place`])
//!    and given back; a script's cut then has its end script run by its mode's leave ([`CutscenePlayer::end_script`]).
//!
//! The actors, their actions and their models are the host's beside this player (the app's `Playing`); the step through
//! them is [`super::step`]. Of the exe's states, 0 (loading the file's resources), 1 (binding and streaming around the
//! cut) and 5 (scrubbing to an absolute time) have no counterpart: the area is loaded whole and the file read at once,
//! and no caller of the two modes enters state 5 (its bit, +0x99 bit 2, has no setter).

mod teardown;
mod types;

pub use teardown::{BindRecord, EndPlace};
pub use types::{CutHeader, Holder, PlayerState, PlayerUpdate, keeps_skip_marker, loads};

#[cfg(test)]
mod tests;

use crate::conversation::cutscene::clock::Clock;
use crate::conversation::cutscene::player::is_finished;
use crate::math::{Quat, Vec3};
use crate::world::World;

/// One cutscene being played.
#[derive(Clone, Debug)]
pub struct CutscenePlayer {
    name: String,
    holder: Holder,
    state: PlayerState,
    clock: Clock,
    run_time: f32,
    end_script: String,
    animatic: String,
    play_until_voice: bool,
    /// The shadow radius and area effects switch, consumed by the renderer at the next change of cut.
    pending_render: Option<(f32, bool)>,
    /// The skip markers' start times, ascending (+0x190).
    skip_markers: Vec<f32>,
    /// Skipped to its end by the player's skip (+0x1B4): as the cut is let go its sounds stop instead of playing out,
    /// and its faces' fades are cancelled.
    skipped_to_end: bool,
    /// Skipped at or past its run time (+0x119, set by `Skip`, cleared by `Start`): a face still playing keeps its
    /// voice as the cut is let go.
    played_through: bool,
    /// The stage every actor's place goes through: position and orientation (+0xA0, +0xB0); the identity for a script's
    /// cut.
    stage: (Vec3, Quat),
    /// The objects bound, in the order bound (+0xEC).
    binds: Vec<BindRecord>,
}

impl CutscenePlayer {
    /// `CutscenePlayer::Load` (0x007E1910): initialize the clock, script, movie and skip markers for a file
    /// that passed [`loads`]. Actor binding follows in the host. The renderer takes the loaded overrides
    /// once through [`Self::apply_render_load`], after restoring any previous cut's globals. That step
    /// delegates the shadow radius to `ShadowReach::begin_cut` and the area switch to `FrameEffects::set_level_effects`.
    pub fn new(
        name: String,
        header: CutHeader,
        holder: Holder,
        stage: (Vec3, Quat),
        mut skip_markers: Vec<f32>,
    ) -> Self {
        let fps = if header.fps == 0 {
            super::DEFAULT_FPS
        } else {
            header.fps
        };
        skip_markers.retain(|&start| keeps_skip_marker(header.run_time, start));
        if skip_markers.len() > 1 {
            skip_markers.sort_by(f32::total_cmp);
        }
        Self {
            name,
            holder,
            state: PlayerState::Bound,
            clock: Clock::new(fps as f32, header.run_time),
            run_time: header.run_time,
            end_script: header.end_script,
            animatic: header.animatic,
            play_until_voice: header.play_until_voice,
            pending_render: Some((header.shadow_radius, header.enable_level_fbes)),
            skip_markers,
            skipped_to_end: false,
            played_through: false,
            stage,
            binds: Vec::new(),
        }
    }

    /// A newly loaded player replaces the previous cut's settings, even when it plays the same file.
    pub fn render_pending(&self) -> bool {
        self.pending_render.is_some()
    }

    /// Apply this load's settings once and return the previous shadow override for teardown.
    pub fn apply_render_load(
        &mut self,
        reach: &mut crate::rendering::shadow_maps::ShadowReach,
        effects: &mut crate::rendering::frame_effects::FrameEffects,
    ) -> Option<f32> {
        let (radius, enabled) = self.pending_render.take()?;
        effects.set_level_effects(enabled);
        Some(reach.begin_cut(radius))
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn holder(&self) -> Holder {
        self.holder
    }

    pub fn is_line_cut(&self) -> bool {
        matches!(self.holder, Holder::Line { .. })
    }

    pub fn state(&self) -> PlayerState {
        self.state
    }

    pub fn is_over(&self) -> bool {
        self.state == PlayerState::Over
    }

    pub fn clock(&self) -> &Clock {
        &self.clock
    }

    /// The time shown, seconds of the cut.
    pub fn time(&self) -> f32 {
        self.clock.time()
    }

    pub fn run_time(&self) -> f32 {
        self.run_time
    }

    pub fn stage(&self) -> (Vec3, Quat) {
        self.stage
    }

    pub fn skipped_to_end(&self) -> bool {
        self.skipped_to_end
    }

    pub fn played_through(&self) -> bool {
        self.played_through
    }

    /// The end script a script's cut runs as its mode is left (`GetEndScript` 0x00691CF0); none for a line's cut or a
    /// file with none.
    pub fn end_script(&self) -> Option<&str> {
        (self.holder == Holder::Script && !self.end_script.is_empty()).then_some(self.end_script.as_str())
    }

    /// `CutscenePlayer::Start` (0x007CD0D0): the running bit set and the played-through byte cleared.
    pub fn start(&mut self) {
        if self.state == PlayerState::Bound {
            self.state = PlayerState::Started;
        }
        self.played_through = false;
    }

    /// `CutscenePlayer::Update` (0x007E3D30) by `dt`, the frame clock's seconds. Started, a cut with a movie of its own
    /// hands it to the movie mode (`ForScript_PlayMovie` 0x006DC680, the name with ".bik", with no test for a '.') and
    /// is over (state 7); any other plays. Playing, the clock moves and the step answers; at the last frame a script's
    /// cut skips itself and answers false in the same update.
    pub fn update(&mut self, dt: f32, world: &mut World) -> PlayerUpdate {
        match self.state {
            PlayerState::Bound => PlayerUpdate::Waiting,
            PlayerState::Over => PlayerUpdate::Over,
            PlayerState::Started if !self.animatic.is_empty() => {
                self.state = PlayerState::Over;
                let mut movie = String::with_capacity(self.animatic.len() + super::actions::MOVIE_EXTENSION.len());
                movie.push_str(&self.animatic);
                movie.push_str(super::actions::MOVIE_EXTENSION);
                world.play_movie(&movie); // `GameModeMovie::PlayMovie` 0x006DC680
                PlayerUpdate::Movie
            }
            PlayerState::Started | PlayerState::Playing => {
                self.state = PlayerState::Playing;
                let step = self.clock.update(dt);
                if self.clock.has_ended() && self.holder == Holder::Script {
                    self.skip();
                }
                PlayerUpdate::Step {
                    step,
                    over: self.is_over(),
                }
            }
        }
    }

    /// `CutscenePlayer::SeekToNextSkipMarker` (0x007CF2E0): the next update jumps to the first skip marker the seconds
    /// have not reached; false where none is left, the music then handed back to `main` where its track asks
    /// (`ReturnToMainIfFlagged` 0x005B73F0, told to the host as [`crate::gui::sound::SoundRequest::MusicReturnToMain`]).
    pub fn seek_to_next_skip_marker(&mut self, world: &mut crate::world::World) -> bool {
        let sought = self.clock.seek_to_next_skip_marker(&self.skip_markers);
        if !sought {
            world.tell(crate::gui::sound::SoundRequest::MusicReturnToMain);
        }
        sought
    }

    /// `CutscenePlayer::Skip` (0x007CD0F0): the running bit cleared and the cut over (state 7), its played-through byte
    /// set where the time shown has reached the run time (equal included). Nothing clears that byte but `Start`.
    pub fn skip(&mut self) {
        self.state = PlayerState::Over;
        if self.run_time <= self.clock.time() {
            self.played_through = true;
        }
    }

    /// The player's skip to its end (the byte +0x1B4 set, then `Skip`): what the cutscene mode's skip does with no
    /// marker left (0x00691E32, 0x00691E3F), and the dialogue's skip of a line's cut (0x0068DCCE).
    pub fn skip_to_end(&mut self) {
        self.skipped_to_end = true;
        self.skip();
    }

    /// The skipped-to-end byte (+0x1B4) alone, as the dialogue's skip sets it on a line's cut it passes (0x0068DCCE).
    pub fn mark_skipped_to_end(&mut self) {
        self.skipped_to_end = true;
    }

    /// `CutscenePlayer::IsFinished` (0x007CD290): its last frame reached, and for a cut that plays until its voice
    /// completes, no line still speaking.
    pub fn is_finished(&self, speaking: bool) -> bool {
        is_finished(self.clock.has_ended(), self.play_until_voice, speaking)
    }
}
