use super::super::ambient::AmbientDialogs;
use super::super::walk::Talk;
use super::super::{Files, Scripts};
use super::DialogueMode;
use crate::game_modes::game_mode_controller::FrameHost;
use crate::gui::ConversationRequest;
use crate::world::World;

/// The dialogue mode's parts the controller's switch calls on ([`FrameHost`]): the conversation's acceptance inside the
/// take (`AcceptData` 0x0068FDA0), its start line in the enter (0x0068FE40) and its deletion in the leave (0x006910D0),
/// each with the script machine and the files the conversation runs with.
pub struct DialogueHost<'a> {
    pub mode: &'a mut DialogueMode,
    pub barks: &'a mut AmbientDialogs,
    pub scripts: &'a mut dyn Scripts,
    pub files: &'a dyn Files,
    /// The line the remote control asks the next conversation accepted to open at, used once.
    pub open_at: Option<u32>,
}

impl FrameHost for DialogueHost<'_> {
    fn accept_conversation(&mut self, world: &mut World, request: ConversationRequest) -> bool {
        let mut talk = Talk {
            world,
            scripts: &mut *self.scripts,
            files: self.files,
        };
        self.mode.accept(&mut talk, self.barks, request, self.open_at.take())
    }

    fn enter_dialogue(&mut self, world: &mut World) {
        let mut talk = Talk {
            world,
            scripts: &mut *self.scripts,
            files: self.files,
        };
        self.mode.enter(&mut talk, self.barks);
    }

    fn delete_conversation(&mut self, world: &mut World) {
        self.mode.leave(&mut Talk {
            world,
            scripts: &mut *self.scripts,
            files: self.files,
        });
    }
}
