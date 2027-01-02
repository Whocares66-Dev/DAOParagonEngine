//! The views the interface's data tree holds (issue #19; moved from the app's tree.rs, #392): a creature of the party,
//! an item, a quest, a save, a store, as the movies read them. Plain data, and the text each answers for a path below
//! it.

mod abilities;
mod book;
mod drag;
mod hud;
mod items;
mod journal;
mod movies;
mod party;
mod saves;
mod text;

pub use abilities::{ChainView, Slot};
pub use book::BookBack;
pub use drag::{
    DragData, ExternalDrag, START_DRAGGING_BUTTON, StartDraggingCall, drag_data_default,
    handle_message_start_dragging_message,
};
pub use hud::{Hud, LOADING_KIND_HUD_KEPT, fill_of, hud_closed_on_mode, hud_on_mode};
pub use items::{ContainerView, ItemView, PaperdollView, StoreView};
pub use journal::{CodexGroupView, CodexView, GroupView, JournalView, PinView, QuestView};
pub use movies::{
    CHARGEN_GO_BACK_METHOD, CHARGEN_GO_BACK_OBJECT, CHARGEN_MOVIE, CONVERSATION_MOVIE, ConversationView, Invoke,
    NPC_LINE_FINISHED_METHOD, NPC_LINE_FINISHED_OBJECT, PLAY_OUTRO_METHOD, PLAY_OUTRO_OBJECT, PLAY_OUTRO_SCENE,
    handle_message_char_gen_go_back_message, handle_message_stop_movie_message,
    invoke_conversation_on_npc_line_finished, play_outro,
};
pub use party::{
    COMMANDS_TABLE, CommandDisplayStrings, EffectIcon, FAILED_RACE_NAME, Member, RACES_TABLE, command_strings,
    race_name, refresh_command_display_strings, refresh_effect_icons,
};
pub use saves::{
    BACKGROUND_NAMES_TABLE, CLASS_NAME_HASH, CLASSES_TABLE, GENDER_NAME_HASH, GENDERS_TABLE, HeroEntry, PartyHero,
    RACE_LABEL_HASH, SaveEntry, SaveView, read_meta_background, read_meta_class, read_meta_gender, read_meta_name,
};
pub use text::number;

#[cfg(test)]
mod tests;
