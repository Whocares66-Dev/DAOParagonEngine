//! Writing a save: the loading mode's save worker (`GameModeLoading::Worker` 0x006C6520, one step a frame on
//! `GameModeLoadingState`+0x70), from the save the proxy began ([`crate::save::ask::SaveAsked`]) to the game handed
//! back.
//!
//! In order:
//! 0. the save asked for as a request for the loading mode ([`crate::world::World::ask_save`]), which the controller's next update
//!    takes or drops (`GameModeLoading::AcceptData` 0x006C6D90: refused while other requests wait on the controller's
//!    stack, unless it is the post-campaign save, or where the controller's base mode does not allow saving;
//!    [`crate::gui::mode_effects::accepts_load_request`]); taken, the mode is entered with the save's kind (3), which
//!    marks a save as being written ([`crate::save::marks::SaveMarks::writing`]), and this worker made;
//! 1. the game paused, then the wait: the frames' seconds summed on the proxy's timer until they pass half a second
//!    (`KeyFrameTimer` 0x006CB330), the sum zeroed when the saving screen's movie reaches its key frame
//!    (`HandleMessage_SaveKeyFrameMessage` 0x006CB370), so the writing begins half a second after the key frame, or
//!    after the mode's start where none comes;
//! 2. to 8. the holders written, the world not advancing between them: the module (arrival point, variables, journal,
//!    world map, plot actions, groups, ambient dialogs), each area of the list and its objects, the party, the player
//!    and the hero, the world database's id pools, the world timer, the event queue, the effect counter, the add-ins,
//!    the metadata. The host writes them as one tree, from the world as it stands paused;
//! 9. the slot's folder emptied and the files written (`SaveGame::Write` 0x00646280): the host's;
//! 10. the frame's picture as `screen.dds`, but for a post-campaign save
//!     ([`crate::save::ask::SaveKind::takes_picture`]);
//! 11. the profile written; unpaused; the mode finished, the controller back to its base mode ([`crate::world::World::finish_save_with`]).

use crate::save::ask::SaveAsked;
use crate::world::World;
use crate::world::properties::property::Kind;
use crate::world::properties::set::List;
use paragon_formats::addins::AddInRecord;
use paragon_formats::save::SavedAddIn;

/// `AddInsManager::WriteToSave` (0x005F03D0): enabled, authorized add-ins and their ten localized titles for
/// `SavegameAddinsList` (field 16006).
pub fn write_add_ins_to_save(records: &[AddInRecord]) -> Vec<SavedAddIn> {
    records
        .iter()
        .filter(|r| r.enabled && (!r.requires_authorization || r.authorized))
        .map(|r| SavedAddIn {
            uid: r.uid.clone(),
            names: r.titles.to_vec(),
        })
        .collect()
}

/// Whether creature property `id` on `object` stores a modifier (an attribute or depletable property, rather than a
/// simple or derived one whose save record omits `Modifier`).
pub fn property_has_modifier(world: &World, object: u32, id: i32) -> bool {
    let prop = match List::of(id) {
        Some((List::Party, index)) => world.party_properties().properties.get(index).and_then(Option::as_ref),
        Some(_) => world.properties(object).and_then(|p| p.property(id)),
        None => None,
    };
    prop.is_some_and(|p| matches!(p.kind(), Kind::Attribute | Kind::Depletable))
}

/// The seconds the save waits after the saving screen's key frame (`KeyFrameTimer` 0x006CB330's 0.5).
pub const KEY_FRAME_WAIT: f32 = 0.5;

/// The explicit result the host returns to the core save worker when writing a save completes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveOutcome {
    /// The save and its sidecars reached disk cleanly.
    Saved,
    /// Writing the save failed; progress did not reach disk.
    Failed { slot: String, error: String },
}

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
    /// The wait has elapsed. The host may still be awaiting the screenshot.
    ReadyToWrite,
}

impl SaveWorker {
    /// The worker of a save the loading mode has taken (step 0, [`crate::world::World::accept_loading`]): at its wait.
    pub(crate) fn new(asked: SaveAsked) -> Self {
        Self {
            asked,
            step: Step::WaitingForKeyFrame { seconds: 0.0 },
        }
    }

    /// The save as the proxy began it.
    pub fn asked(&self) -> &SaveAsked {
        &self.asked
    }

    /// Once the worker leaves step 1, later key frames cannot restart its timer.
    pub fn ready_to_write(&self) -> bool {
        self.step == Step::ReadyToWrite
    }

    /// One frame of the wait (step 1): `seconds` the frame's, `key_frame` whether the saving screen's movie sent its
    /// key frame this frame. Answers true once, when the host can start writing (steps 2 to 10): the sum past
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
            self.step = Step::ReadyToWrite;
            return true;
        }
        false
    }
}
