//! Game mode 5, the cutscene mode (`GameModeCutscene`, vtable 0x00B0E76C, one instance): the mode a script's cutscene plays
//! in. It holds what the mode itself keeps: the cut handed in with its request, its finished byte, the subtitle it serves
//! the interface.
//!
//! What happens, in order:
//! 1. LoadCutscene (0x0066D230) loads the cut ([`super::cutscene_player::loads`]); only a cut that loads files the request
//!    for mode 5 with the cut as its data (`World::load_cutscene`). The take hands the data over ([`CutsceneMode::accept`],
//!    `AcceptData` 0x00691D20) and enters the mode.
//! 2. The enter (0x00692980) clears the finished byte and the subtitle ([`CutsceneMode::enter`]), holds the world's clocks,
//!    turns saving off and lets the party's area slots go (the controller's switch); the host takes the cut
//!    ([`CutsceneMode::take_request`]), stops the controlled creature, binds the actors and starts the player.
//! 3. Each frame the player is updated with the frame clock's seconds (`Update` 0x00692C60); a skip goes to the next skip
//!    marker or ends the cut ([`CutsceneMode::skip`]); a spoken line sets the subtitle and its voice's end clears it.
//! 4. When the player's update answers false the mode is finished (`MarkFinished` 0x00691F40) and the controller's switch
//!    leaves it ([`crate::world::World::finish_cutscene`]): the subtitle cleared, then inside the leave the player torn down
//!    and the end script run with the mode still 5 and the world held (the host's [`FrameHost::end_cutscene`]), then the
//!    clocks let go and the next mode entered.
//!
//! The camera pose the enter saves and the leave puts back is the camera's (the app's rig driver); the cut's view is the
//! player's step's.

use crate::conversation::cutscene::cutscene_player::CutscenePlayer;
use crate::game_modes::game_mode_controller::FrameHost;
use crate::world::World;

/// A cut a script asked for, as the request's data carries it (`GameModeCutsceneData`, +4 the player): the resource's
/// name and LoadCutscene's pairs of an actor's tag and the object that plays it, bound as the cut loads
/// (`BindObjectIdToActorByTag` 0x007E3390, [`super::player::bind_object_id_to_actor_by_tag`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CutsceneRequest {
    pub name: String,
    pub pairs: Vec<(String, u32)>,
}

/// The cutscene mode's own state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CutsceneMode {
    /// The cut handed in and not yet entered (+0xD4).
    request: Option<CutsceneRequest>,
    /// The player's update answered false (+0xCC, `IsFinished` 0x006922D0): the controller's next take leaves the mode.
    finished: bool,
    /// The subtitle served as `Cutscene.SubtitleText` (+0xA4).
    subtitle: Subtitle,
}

/// The subtitle the mode serves (`SetSubtitle` 0x00691FF0, `ClearSubtitle` 0x006920B0): the line last set, a string
/// reference, and whether it has a voice.
///
/// The exe stores the empty text where the line has a voice and the subtitles option (`CClientOptions+0x78`) is below 1,
/// read as the line is set; here the option is read as the text is shown ([`Subtitle::shown`]), the interface's options
/// being the host's. Only a change of the option during a voiced line tells the two apart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Subtitle {
    line: Option<u32>,
    voiced: bool,
}

impl Subtitle {
    /// `SetSubtitle`: the line's text, with whether its voice plays.
    pub fn set(&mut self, line: Option<u32>, voiced: bool) {
        *self = Subtitle { line, voiced };
    }

    /// `ClearSubtitle`: emptied where `line` is none or is the line shown, so a line's voice ending clears only its own.
    pub fn clear(&mut self, line: Option<u32>) {
        if line.is_none() || line == self.line {
            *self = Subtitle::default();
        }
    }

    /// The text shown with the subtitles option at `level`: nothing for a voiced line below 1.
    pub fn shown(&self, level: i32) -> Option<u32> {
        self.line.filter(|_| level >= 1 || !self.voiced)
    }
}

/// What the cutscene mode's skip did (`HandleMessage_SkipCutsceneMessage` 0x00691D60).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CutsceneSkip {
    /// The next update jumps to the next skip marker.
    ToMarker,
    /// No marker left: the cut is over at its next update, its sounds to stop as it is let go; the music goes back to its
    /// main track (`SeekToNextSkipMarker` 0x007CF2E0 with none left).
    ToEnd,
}

impl CutsceneMode {
    /// `AcceptData` (0x00691D20): the cut the take hands over with the request.
    pub(crate) fn accept(&mut self, request: CutsceneRequest) {
        self.request = Some(request);
    }

    /// The cut handed in and not yet taken.
    pub fn request(&self) -> Option<&CutsceneRequest> {
        self.request.as_ref()
    }

    /// The enter's first step (0x00692980): the cut handed in becomes the one played; the host builds its player.
    pub fn take_request(&mut self) -> Option<CutsceneRequest> {
        self.request.take()
    }

    /// The enter's own state (0x00692980): finished cleared, the subtitle emptied.
    pub(crate) fn enter(&mut self) {
        self.finished = false;
        self.subtitle = Subtitle::default();
    }

    /// `MarkFinished` (0x00691F40): the finished byte the controller's take reads.
    pub(crate) fn mark_finished(&mut self) {
        self.finished = true;
    }

    /// `IsFinished` (0x006922D0).
    pub fn is_finished(&self) -> bool {
        self.finished
    }

    pub fn subtitle(&self) -> &Subtitle {
        &self.subtitle
    }

    pub fn subtitle_mut(&mut self) -> &mut Subtitle {
        &mut self.subtitle
    }

    /// `HandleMessage_SkipCutsceneMessage` (0x00691D60): the player jumps to its next skip marker; with none left its
    /// skipped-to-end byte is set and it is skipped to its end (0x00691E32, 0x00691E3F).
    pub fn skip(player: &mut CutscenePlayer) -> CutsceneSkip {
        if player.seek_to_next_skip_marker() {
            CutsceneSkip::ToMarker
        } else {
            player.skip_to_end();
            CutsceneSkip::ToEnd
        }
    }
}

impl World {
    /// The cutscene mode finished (`MarkFinished` 0x00691F40) and its switch made in the call: the leave (0x00692450) runs
    /// the host's [`FrameHost::end_cutscene`] (the player torn down, the end script) with the mode still 5 and the world
    /// held, then lets the clocks go, and the take enters the next mode, a request the end script filed included. The exe
    /// makes the switch at the head of the controller's next update (0x00641F9A); it is made here in the call, in the same
    /// order inside the leave, as a conversation's close makes the dialogue mode's
    /// ([`crate::conversation::dialogue_mode::DialogueMode::close`]). Where the mode is no longer 5 the host's end runs
    /// all the same, once (a host's end takes its player).
    pub fn finish_cutscene(&mut self, host: &mut dyn FrameHost) {
        if self.mark_cutscene_finished() {
            self.switch_mode_now_with(host);
        }
        host.end_cutscene(self);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `SetSubtitle` 0x00691FF0: a voiced line shows no text below the subtitles option's 1; an unvoiced line always shows.
    #[test]
    fn a_voiced_line_shows_its_subtitle_only_with_the_option_on() {
        let mut s = Subtitle::default();
        s.set(Some(7), true);
        assert_eq!((s.shown(0), s.shown(1), s.shown(2)), (None, Some(7), Some(7)));
        s.set(Some(8), false);
        assert_eq!(s.shown(0), Some(8));
    }

    /// `ClearSubtitle` 0x006920B0: a voice's end empties only its own line's text; an empty argument empties any.
    #[test]
    fn a_voice_ending_clears_only_its_own_line() {
        let mut s = Subtitle::default();
        s.set(Some(7), false);
        s.clear(Some(6));
        assert_eq!(s.shown(1), Some(7), "another line's voice");
        s.clear(Some(7));
        assert_eq!(s.shown(1), None);
        s.set(Some(7), false);
        s.clear(None);
        assert_eq!(s.shown(1), None);
    }
}
