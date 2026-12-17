//! The conversation's text on screen.

use crate::conversation::dialogue::RealConversation;
use crate::conversation::dialogue::open_conversation::{Dialogue, RepliesHeld};
use crate::conversation::dialogue::talks::{Talks, dialog_tags};
use bevy::prelude::*;
use paragon_core::conversation as rules;
use paragon_core::game::party::PartyData;
use paragon_core::world::ActiveParty;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object_table::Objects;

#[derive(Component)]
pub(super) struct DialogueText;

/// "(Continue.)": an empty reply's text after a line with no voice in game (AddResponse 0x00690ABC).
#[cfg(feature = "gui")]
pub(super) const CONTINUE: u32 = 181162;

pub(super) fn setup_text(mut commands: Commands) {
    // The interface on a camera of its own, drawn over the frame after it is finished: the
    // vanilla path's colour grade (a full-screen pass) would otherwise draw over it. The vanilla
    // camera's frame is an 8-bit gamma texture of its own (frame_space.rs), so this camera has a texture
    // of its own too, which it clears to nothing each frame (not left as it was) and Bevy
    // blends over the frame.
    commands.spawn((
        Camera2d,
        bevy::render::view::Msaa::Off,
        Camera {
            order: 1,
            clear_color: ClearColorConfig::Custom(Color::NONE),
            ..default()
        },
        IsDefaultUiCamera,
    ));
    commands.spawn((
        DialogueText,
        Text::new(""),
        TextFont {
            font_size: bevy::text::FontSize::Px(20.0),
            ..default()
        },
        TextColor(Color::srgb(0.95, 0.92, 0.85)),
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.0)),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Percent(15.0),
            right: Val::Percent(15.0),
            bottom: Val::Px(40.0),
            padding: UiRect::all(Val::Px(12.0)),
            ..default()
        },
    ));
}

/// The placeholder's text for the line shown and its backing's colour, read from the rules (the speaker's tag, the
/// line's markup); none where nothing is to change ([`show`] puts it on screen).
pub(super) fn shown_text(
    party_id: Option<Res<ActiveParty>>,
    party: Option<Res<PartyData>>,
    table: Option<Res<Objects>>,
    objects: Query<&Object>,
    dialogue: Res<Dialogue>,
    talks: Res<Talks>,
    held: Res<RepliesHeld>,
    real: Option<Res<RealConversation>>,
    install: Res<crate::world::level::Install>,
    mut tags: Local<Vec<(String, String)>>,
) -> Option<(String, Color)> {
    let (Some(party_id), Some(party), Some(table)) = (party_id, party, table) else {
        return None;
    };
    if real.is_some() {
        return None;
    }
    if tags.is_empty() {
        *tags = dialog_tags(&install.0);
    }
    let get = |id: u32| table.entity(id).and_then(|entity| objects.get(entity).ok());
    let party_names = get(party_id.0).map(|_| &party.names);
    let mode = &dialogue.mode;
    let (Some(_), Some(file), Some(owner)) = (mode.shown_line(), mode.file(), dialogue.owner()) else {
        return Some((String::new(), Color::srgba(0.0, 0.0, 0.0, 0.0)));
    };
    // Who speaks as resolved (an inactive speaker's line is the owner's).
    let speaker = mode
        .cut_speaker_tag()
        .or_else(|| {
            mode.speaker()
                .and_then(get)
                .or_else(|| get(owner))
                .map(|o| o.tag.as_str())
        })
        .unwrap_or_default();
    let words = rules::text::plain_line_with_names(&tags, party_names, &talks.npc_text(mode));
    let mut shown = if words.is_empty() {
        String::new()
    } else {
        format!(
            "{speaker}: {words}
"
        )
    };
    let offered = mode.offered() && !held.0;
    if !offered {
        // A line's cut playing, or its voice: its replies come at its timer.
        shown.push_str(
            "
[Space: skip]",
        );
    } else if mode.replies().is_empty() {
        shown.push_str(
            "
[Space]",
        );
    }
    for (i, r) in mode.replies().iter().enumerate().filter(|_| offered) {
        let raw = match r.line().and_then(|i| file.line(i)) {
            Some(l) => talks.line_text(l.text, l.inline_text.as_deref()),
            None => String::new(),
        };
        let words = rules::text::plain_line_with_names(&tags, party_names, &raw);
        let words = if words.is_empty() {
            "[Continue]".to_owned()
        } else {
            words
        };
        shown.push_str(&format!(
            "
{}. {words}",
            i + 1
        ));
    }
    Some((shown, Color::srgba(0.0, 0.0, 0.0, 0.6)))
}

/// The placeholder's text [`shown_text`] read put on screen, and its backing, where it changed.
pub(super) fn show(
    In(shown): In<Option<(String, Color)>>,
    mut text: Query<(&mut Text, &mut BackgroundColor), With<DialogueText>>,
) {
    let Some((shown, backing)) = shown else {
        return;
    };
    let Ok((mut text, mut back)) = text.single_mut() else {
        return;
    };
    if text.0 != shown {
        text.0 = shown;
        back.0 = backing;
    }
}
