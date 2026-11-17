//! The conversation's text on screen.

use crate::conversation::dialogue::RealConversation;
use crate::conversation::dialogue::lines::line;
use crate::conversation::dialogue::open_conversation::{Dialogue, RepliesHeld};
use crate::conversation::dialogue::talks::{Talks, dialog_tags};
use crate::scripting::ScriptWorld;
use bevy::prelude::*;
use paragon_core::conversation as rules;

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

pub(super) fn show(
    mut dialogue: ResMut<Dialogue>,
    talks: Res<Talks>,
    world: Res<ScriptWorld>,
    held: Res<RepliesHeld>,
    real: Option<Res<RealConversation>>,
    mut text: Query<(&mut Text, &mut BackgroundColor), With<DialogueText>>,
    install: Res<crate::world::level::Install>,
    mut tags: Local<Vec<(String, String)>>,
) {
    if real.is_some() {
        return;
    }
    if tags.is_empty() {
        *tags = dialog_tags(&install.0);
    }
    let Ok((mut text, mut back)) = text.single_mut() else {
        return;
    };
    let Some(playing) = dialogue.0.as_mut() else {
        if !text.0.is_empty() {
            text.0.clear();
            back.0 = Color::srgba(0.0, 0.0, 0.0, 0.0);
        }
        return;
    };
    let Some(npc) = line(&playing.conversation, playing.line).cloned() else {
        return;
    };
    // Who speaks as resolved (an inactive speaker's line is the owner's); a passed-over line shows
    // its replies alone.
    let speaker = world
        .0
        .get(rules::speaker_of(&world.0, playing.owner, &npc.speaker))
        .map_or_else(|| playing.owner_tag.clone(), |o| o.tag.clone());
    let words = rules::text::plain_line(&tags, &world.0, &talks.text(npc.text));
    let mut shown = if words.is_empty() {
        String::new()
    } else {
        format!("{speaker}: {words}\n")
    };
    let offered = playing.timer.offered() && !held.0;
    if !offered {
        // A line's cut playing, or its voice: its replies come at its timer.
        shown.push_str("\n[Space: skip]");
    } else if playing.replies.is_empty() {
        shown.push_str("\n[Space]");
    }
    for (i, r) in playing.replies.iter().enumerate().filter(|_| offered) {
        let said = line(&playing.conversation, *r).map(|l| l.text).unwrap_or(u32::MAX);
        let words = rules::text::plain_line(&tags, &world.0, &talks.text(said));
        let words = if words.is_empty() {
            "[Continue]".to_owned()
        } else {
            words
        };
        shown.push_str(&format!("\n{}. {words}", i + 1));
    }
    if text.0 != shown {
        text.0 = shown;
        back.0 = Color::srgba(0.0, 0.0, 0.0, 0.6);
    }
}
