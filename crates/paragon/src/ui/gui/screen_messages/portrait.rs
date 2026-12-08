use bevy::prelude::*;

/// The party member a right click on a portrait is for: the portrait's rollover made it the cursor's target
/// (`GameModeExplore.GUITargetedPlayer`), and the engine's primary action on another member of the party is to talk to
/// it (0x0070CAD0's kind 3, lib-agent-2's reading of 0x00712830; DAOLib dev/GUI.md).
#[derive(Resource, Default)]
pub(in crate::ui::gui) struct TalkAsked(pub(in crate::ui::gui) Option<u32>);

/// The conversation a portrait's right click asks for, read from the rules; [`talk_to`] takes the ask and starts it, in
/// the same system (piped: the read and the writes run as one, in this frame).
pub(in crate::ui::gui) fn portrait_talk(
    party: Res<paragon_core::game::party::PartyData>,
    objects: Res<paragon_core::world::state::object_table::Objects>,
    object_data: Query<&paragon_core::world::state::object::Object>,
    orders: Query<&paragon_core::game::commands::queue::Orders>,
    asked: Res<TalkAsked>,
    dialogue: Res<crate::conversation::dialogue::open_conversation::Dialogue>,
) -> Option<crate::conversation::dialogue::StartConversation> {
    let member = asked.0?;
    let controlled = paragon_core::game::party::selection::controlled(&party);
    // Another member than the one controlled, the controlled creature having no order (the engine's rule), and no
    // conversation playing.
    if dialogue.is_playing()
        || member == controlled
        || !objects
            .entity(controlled)
            .and_then(|e| orders.get(e).ok())
            .is_some_and(|o| o.current.is_none() && o.commands.is_empty())
        || !party.membership.active().contains(&member)
    {
        return None;
    }
    let object = objects.entity(member).and_then(|e| object_data.get(e).ok())?;
    if !object.dialog.is_set() {
        return None;
    }
    let dialog = &object.dialog.conversation;
    let tag = object.tag.clone();
    info!("portrait right click: talk to {tag}");
    Some(crate::conversation::dialogue::StartConversation {
        owner: member,
        other: paragon_core::scripting::value::OBJECT_INVALID,
        tag,
        file: dialog.to_owned(),
        forced: false,
    })
}

/// [`portrait_talk`]'s writes: the ask taken, whether or not it starts a conversation, and the conversation started.
pub(in crate::ui::gui) fn talk_to(
    In(start): In<Option<crate::conversation::dialogue::StartConversation>>,
    mut asked: ResMut<TalkAsked>,
    mut starts: MessageWriter<crate::conversation::dialogue::StartConversation>,
) {
    if asked.0.is_none() {
        return;
    }
    asked.0 = None;
    if let Some(start) = start {
        starts.write(start);
    }
}
