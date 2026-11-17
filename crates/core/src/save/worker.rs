//! Writing a save: the loading mode's save worker (`GameModeLoading::Worker` 0x006C6520, one step a frame on
//! `GameModeLoadingState`+0x70), from the save the proxy began ([`crate::save::ask::SaveAsked`]) to the game handed back.
//!
//! In order:
//! 0. the loading mode takes the request or drops it (`GameModeLoading::AcceptData` 0x006C6D90: refused while other
//!    requests wait on the controller's stack, unless it is the post-campaign save, or where the controller's base mode
//!    does not allow saving; [`crate::gui::mode_effects::accepts_load_request`]); taken, the mode is entered with the
//!    save's kind (3), which marks a save as being written ([`crate::save::marks::SaveMarks::writing`]);
//! 1. the game paused, then the wait: the frames' seconds summed on the proxy's timer until they pass half a second
//!    (`KeyFrameTimer` 0x006CB330), the sum zeroed when the saving screen's movie reaches its key frame
//!    (`HandleMessage_SaveKeyFrameMessage` 0x006CB370), so the writing begins half a second after the key frame, or after
//!    the mode's start where none comes;
//! 2. to 8. the holders written, the world not advancing between them: the module (arrival point, variables, journal,
//!    world map, plot actions, groups, ambient dialogs), each area of the list and its objects, the party, the player and
//!    the hero, the world database's id pools, the world timer, the event queue, the effect counter, the add-ins, the
//!    metadata. The host writes them as one tree, from the world as it stands paused;
//! 9. the slot's folder emptied and the files written (`SaveGame::Write` 0x00646280): the host's;
//! 10. the frame's picture as `screen.dds`, but for a post-campaign save ([`crate::save::ask::SaveKind::takes_picture`]);
//! 11. the profile written; unpaused; the mode finished, the controller back to its base mode ([`SaveWorker::finish`]).

use crate::save::ask::SaveAsked;
use crate::world::World;

/// The seconds the save waits after the saving screen's key frame (`KeyFrameTimer` 0x006CB330's 0.5).
pub const KEY_FRAME_WAIT: f32 = 0.5;

/// A save the loading mode has taken, between its first frame and its writing.
#[derive(Clone, Debug)]
pub struct SaveWorker {
    asked: SaveAsked,
    step: Step,
}

/// Where the worker stands.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    /// Step 1: the frames' seconds summed since the mode's start or the key frame (the proxy's +0x16C).
    WaitingForKeyFrame { seconds: f32 },
    /// Steps 2 to 10 handed to the host: the save is written.
    Written,
}

impl SaveWorker {
    /// The loading mode asked for with the save's request (`CClientExoApp::BeginSave` 0x005D7FC0's `SetGameMode(9, 1, data)`)
    /// and taken or dropped (step 0 of the module's head). Taken: the loading mode entered with the save's kind, the save
    /// marked as being written, and the worker at its wait. Dropped: nothing changes, and the module's PRESAVE, run when
    /// the save was begun, stays run.
    pub fn begin(world: &mut World, asked: SaveAsked) -> Option<Self> {
        use crate::gui::mode_effects::{LoadKind, LoadRequest, accepts_load_request};
        let request = LoadRequest::for_kind(LoadKind::Save as i32, asked.kind.number());
        if !accepts_load_request(request, &world.game_mode_controller) {
            return None;
        }
        world.ask_loading(LoadKind::Save as i32);
        world.switch_mode_now();
        world.save_marks.save_accepted();
        Some(Self {
            asked,
            step: Step::WaitingForKeyFrame { seconds: 0.0 },
        })
    }

    /// The save as the proxy began it.
    pub fn asked(&self) -> &SaveAsked {
        &self.asked
    }

    /// One frame of the wait (step 1): `seconds` the frame's, `key_frame` whether the saving screen's movie sent its key
    /// frame this frame. Answers true once, on the frame the host writes the save (steps 2 to 10): the sum past
    /// [`KEY_FRAME_WAIT`], a key frame zeroing it first, so exactly the wait is not past it and a frame's overshoot is
    /// dropped.
    pub fn update(&mut self, seconds: f32, key_frame: bool) -> bool {
        let Step::WaitingForKeyFrame { seconds: waited } = &mut self.step else {
            return false;
        };
        if key_frame {
            *waited = 0.0;
        }
        *waited += seconds;
        if *waited > KEY_FRAME_WAIT {
            self.step = Step::Written;
            return true;
        }
        false
    }

    /// Step 11, once the host has written the save: no save is being written any more, the loading mode is finished and the
    /// controller goes back to its base mode, the mode the save was asked from (`SetLoadKind(0)`, `SetGameMode` with the
    /// controller's base request, 0x005D5E90), which the controller's next update enters. The game's unpause
    /// (`SetPaused(0, 0)`, whatever the pause was before) is the host's clock.
    pub fn finish(self, world: &mut World) {
        world.save_marks.save_written();
        let base = world.game_mode_controller.base_request_mode();
        world.set_game_mode(base, true);
        world.mark_loading_finished();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save::ask::SaveKind;

    fn worker() -> SaveWorker {
        SaveWorker {
            asked: SaveAsked {
                kind: SaveKind::Manual,
                slot: 1,
                description: String::new(),
            },
            step: Step::WaitingForKeyFrame { seconds: 0.0 },
        }
    }

    /// The frame the save is written on, by the frames' seconds and the frame the key frame arrives in (none for no key
    /// frame): half a second from the mode's start or from the key frame, exactly half a second not being past it
    /// (0x006CB330, 0x006CB370).
    #[test]
    fn the_save_is_written_half_a_second_after_the_key_frame() {
        #[rustfmt::skip]
        let cases: &[(&str, &[f32], Option<usize>, Option<usize>)] = &[
            // (case, the frames' seconds, the key frame's frame, the frame written on)
            ("no key frame: half a second from the start", &[0.25, 0.25, 0.01], None, Some(2)),
            ("the frames add up below the wait", &[0.125, 0.125, 0.125, 0.125, 0.125], None, Some(4)),
            ("exactly the wait is not past it", &[0.25, 0.25], None, None),
            ("one long frame is past it at once", &[0.75], None, Some(0)),
            ("the key frame starts the wait again", &[0.3, 0.1, 0.4, 0.1], Some(1), Some(3)),
            ("a sum already past the wait waits again from the key frame", &[0.375, 0.25, 0.25, 0.125], Some(1), Some(3)),
        ];
        for &(case, frames, key_frame, written) in cases {
            let mut w = worker();
            let mut got = None;
            for (n, &seconds) in frames.iter().enumerate() {
                if w.update(seconds, key_frame == Some(n)) {
                    assert!(got.is_none(), "{case}: written once");
                    got = Some(n);
                }
            }
            assert_eq!(got, written, "{case}");
        }
    }

    /// Once written, the worker asks for no second writing whatever the frames bring.
    #[test]
    fn a_save_is_written_once() {
        let mut w = worker();
        assert!(w.update(1.0, false));
        assert!(!w.update(1.0, false) && !w.update(0.0, true));
    }
}
