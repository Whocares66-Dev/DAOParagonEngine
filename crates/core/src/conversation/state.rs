//! What the world keeps of the conversations and the cut a script plays: one resource of the Bevy world under
//! [`World`], the conversation's concern of what `WorldState` held (#532, the objects' plan, section 3: the world's
//! fields that are no object's become resources, one per concern).

use crate::conversation::cutscene::cutscene_mode::CutsceneMode;
use crate::conversation::globals::ConversationGlobals;
use crate::conversation::keep_out::KeepOut;
use crate::world::World;

/// The conversation's state as the world keeps it: the cutscene mode's own, the lines seen once in a game, the globals
/// a line's scripts read, the deletion's flag and the dialogue mode's box. The rules reach it through
/// [`World::conversation_state`] and [`World::conversation_state_mut`], a host through `Res<ConversationState>`; a new
/// world has the default ([`World::install`]), a world moved in or a module unloaded brings its own.
#[derive(Clone, Debug, Default, bevy_ecs::resource::Resource)]
pub struct ConversationState {
    /// Game mode 5's own state: the cut handed in, its finished byte, its subtitle ([`CutsceneMode`]).
    pub cutscene_mode: CutsceneMode,
    /// The conversation lines spoken whose Visibility is 2, offered once in a game, by their text's string reference:
    /// the engine keeps them on the player (PlayLine's 0x007F1700 adds a line's text id to a list at +0x2F0 of the
    /// player object, IsLineAvailable's 0x007F0C80 refuses one in it). The host's conversations keep and read them
    /// (paragon's dialogue.rs). A vector as the engine's, each id once (`MarkLineSeenInGame` 0x007F1700 pushes one its
    /// `VectorIndexOf` does not find) and in the order spoken, which is the order a save writes them in
    /// (`CCParty::WriteToSave` 0x006343A0, the loop at 0x00634700).
    pub lines_spoken: Vec<u32>,
    /// The client app's conversation globals, which every conversation action and condition sets before its script and
    /// does not restore (the action 0x007EEDC0 at 0x007EEDF1 and 0x007EEE00; the condition 0x007F0420; DAOLib
    /// dev/PLOTS.md): what GetConversationEntryParameter (443, 0x0065DBD0) and DialogIsAmbient (344, 0x0065DC00) read.
    pub globals: ConversationGlobals,
    /// The dialogue mode's conversation being deleted (its `Conversation` +0x94, set by `~Conversation` 0x007F0F50 as
    /// it begins, so while its end action runs and the participants are released; `HasParticipant` 0x007F0930 answers
    /// false then). Each conversation has its own byte, but `IsParticipant` 0x0068CC30 asks only the mode's (+0x1C8): a
    /// bark's deletion sets none here.
    pub ending: bool,
    /// The dialogue mode's box that walkers are kept out of, and the walkers it has held (`GameModeDialog`
    /// +0x2D0..+0x2E4 and +0x2F0; [`KeepOut`]). Set as a line is shown (`ShowLine` 0x0068E250), zeroed by the mode's
    /// leave.
    pub keep_out: KeepOut,
}

impl World {
    /// The conversation's state ([`ConversationState`]).
    pub fn conversation_state(&self) -> &ConversationState {
        self.ecs().resource::<ConversationState>()
    }

    /// [`World::conversation_state`], to change it.
    pub fn conversation_state_mut(&mut self) -> &mut ConversationState {
        self.ecs_mut().resource_mut::<ConversationState>().into_inner()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: a line each world has spoken.
    const MADE: u32 = 11;
    const NEXT: u32 = 22;

    /// When a world made beside is moved into a Bevy world (a host's start, a test's), the conversation's state it kept
    /// shall be the rules' world's; when a module is unloaded for the next, the next module's shall stand in its place.
    #[test]
    fn the_conversation_state_comes_with_the_world_moved_in_and_the_next_module() {
        let mut made = World::default();
        made.conversation_state_mut().lines_spoken.push(MADE);
        let mut ecs = bevy_ecs::world::World::new();
        World::install(&mut ecs);
        let world = made.move_into(&mut ecs);
        assert_eq!(world.conversation_state().lines_spoken, [MADE]);
        let mut next = World::default();
        next.conversation_state_mut().lines_spoken.push(NEXT);
        world.unload_module(next);
        assert_eq!(world.conversation_state().lines_spoken, [NEXT]);
    }
}
