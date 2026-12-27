//! The keyboard drawn where a console movie asks for a text ([`paragon_core::gui::text_entry`]): the pad's events of
//! the frame go to it and not to the movies, the real keyboard types into it, and it is drawn above them.

use bevy::input::keyboard::KeyboardInput;
use bevy::picking::Pickable;
use bevy::prelude::*;
use bevy::text::{FontSize, FontSource};
use bevy::window::PrimaryWindow;
use paragon_core::gui::controller::event_type;
use paragon_core::gui::text_entry::{Key, Outcome, TextEntry};
use paragon_core::input::InputState;
use paragon_core::input::tables::Group;

use super::gui::SharedTree;
use super::stats_overlay::{
    BASE_DIVIDER_BOTTOM, BASE_PAD_X, BASE_PAD_Y, BASE_RADIUS, BASE_TITLE_SIZE, CARD_BORDER, FONT_FILE,
    OVERLAY_CAMERA_ORDER, OVERLAY_Z_INDEX, TEXT_GOLD, compute_overlay_scale,
};
use crate::input::controller::{ControllerState, poll_controller};
use crate::world::level::Install;

/// Behind the keys, over whatever screen asked: hardly seen through, unlike the statistics' card.
const BACKGROUND: Color = Color::srgba(0.04, 0.03, 0.025, 0.96);
const KEY: Color = Color::srgba(0.875, 0.808, 0.608, 0.10);
const KEY_WIDTH: f32 = 42.0;
const KEY_GAP: f32 = 4.0;
/// A row of the most letters (twelve).
const WIDTH: f32 = 12.0 * KEY_WIDTH + 11.0 * KEY_GAP;

pub struct TextEntryPlugin;

impl Plugin for TextEntryPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DrawnKeyboard>()
            .add_systems(
                PreUpdate,
                enter_text.after(poll_controller).before(crate::input::InputSet::Read),
            )
            .add_systems(Update, show.after(paragon_plugin::ModStage::FrameStep));
    }
}

/// What is drawn.
#[derive(Resource, Default)]
struct DrawnKeyboard {
    entry: Option<TextEntry>,
    scale: f32,
    font: Option<Handle<Font>>,
    nodes: Vec<Entity>,
}

fn enter_text(
    tree: Res<SharedTree>,
    mut controller: ResMut<ControllerState>,
    mut keyboard: MessageReader<KeyboardInput>,
    mut input: Option<ResMut<InputState>>,
) {
    let mut tree = tree.lock();
    // Still so in the frame it closes: the key that closed it is not the movies'.
    let up = tree.controller.text_entry.is_some();
    if controller.entering_text != up {
        controller.entering_text = up;
        if let Some(input) = &mut input {
            if up {
                input.modes.push(Group::Console);
            } else {
                input.modes.pop(Group::Console);
            }
        }
    }
    let Some(entry) = &mut tree.controller.text_entry else {
        keyboard.clear();
        return;
    };
    let mut outcome = None;
    // The movies hear of what was let go: the button that asked for the keyboard is still down in them.
    controller.movie_events.retain(|&event| {
        if outcome.is_none() {
            outcome = entry.pad(event);
        }
        event.event_type == event_type::RELEASED
    });
    for key in keyboard.read().filter(|k| k.state.is_pressed()) {
        if outcome.is_some() {
            break;
        }
        match key.key_code {
            KeyCode::Escape => outcome = Some(Outcome::Canceled),
            KeyCode::Enter | KeyCode::NumpadEnter => outcome = entry.enter(),
            KeyCode::Backspace => entry.delete(),
            _ => entry.insert(key.text.as_deref().unwrap_or_default()),
        }
    }
    if let Some(outcome) = outcome {
        tree.close_text_entry(outcome);
    }
}

fn show(
    mut commands: Commands,
    tree: Res<SharedTree>,
    mut drawn: ResMut<DrawnKeyboard>,
    install: Option<Res<Install>>,
    mut fonts: Option<ResMut<Assets<Font>>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    ui_scale: Option<Res<paragon_plugin::gui::UiScale>>,
) {
    let entry = tree.lock().controller.text_entry.clone();
    let scale = compute_overlay_scale(windows.single().ok(), ui_scale.as_deref());
    if drawn.entry == entry && (entry.is_none() || drawn.scale == scale) {
        return;
    }
    for node in drawn.nodes.drain(..) {
        commands.entity(node).despawn();
    }
    if drawn.font.is_none()
        && let (Some(install), Some(fonts)) = (&install, &mut fonts)
        && let Ok(bytes) = install.0.read(FONT_FILE)
    {
        drawn.font = Some(fonts.add(Font::from_bytes(bytes)));
    }
    if let Some(entry) = &entry {
        let font = drawn.font.clone().map_or_else(FontSource::default, FontSource::Handle);
        drawn.nodes = draw(&mut commands, entry, &font, scale);
    }
    drawn.scale = scale;
    drawn.entry = entry;
}

fn draw(commands: &mut Commands, entry: &TextEntry, font: &FontSource, scale: f32) -> Vec<Entity> {
    let px = |size: f32| Val::Px((size * scale).round());
    let text = |text: String, color: Color| {
        (
            Text::new(text),
            TextFont {
                font: font.clone(),
                font_size: FontSize::Px((BASE_TITLE_SIZE * scale).round()),
                ..default()
            },
            TextColor(color),
            Pickable::IGNORE,
        )
    };
    let camera = commands
        .spawn((
            Camera2d,
            bevy::render::view::Msaa::Off,
            Camera {
                order: OVERLAY_CAMERA_ORDER + 1,
                clear_color: ClearColorConfig::None,
                ..default()
            },
        ))
        .id();
    let root = commands
        .spawn((
            bevy::ui::UiTargetCamera(camera),
            GlobalZIndex(OVERLAY_Z_INDEX),
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .with_children(|root| {
            root.spawn((
                Pickable::IGNORE,
                Node {
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    row_gap: px(KEY_GAP),
                    padding: UiRect::axes(px(BASE_PAD_X), px(BASE_PAD_Y)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(px(BASE_RADIUS)),
                    ..default()
                },
                BackgroundColor(BACKGROUND),
                BorderColor::all(CARD_BORDER),
            ))
            .with_children(|card| {
                card.spawn(text(entry.title.clone(), TEXT_GOLD));
                card.spawn((
                    Pickable::IGNORE,
                    Node {
                        width: px(WIDTH),
                        margin: UiRect::vertical(px(BASE_DIVIDER_BOTTOM)),
                        padding: UiRect::axes(px(BASE_PAD_Y), px(BASE_DIVIDER_BOTTOM)),
                        ..default()
                    },
                    BackgroundColor(KEY),
                ))
                .with_children(|line| {
                    line.spawn(text(format!("{}|", entry.text), Color::WHITE));
                });
                for (row, keys) in entry.rows().into_iter().enumerate() {
                    card.spawn((
                        Pickable::IGNORE,
                        Node {
                            column_gap: px(KEY_GAP),
                            ..default()
                        },
                    ))
                    .with_children(|line| {
                        for (column, key) in keys.into_iter().enumerate() {
                            let chosen = entry.chosen() == (row, column);
                            let (label, wide) = label(entry, key);
                            line.spawn((
                                Pickable::IGNORE,
                                Node {
                                    width: px(if wide { WIDTH / 5.0 - KEY_GAP } else { KEY_WIDTH }),
                                    height: px(KEY_WIDTH),
                                    justify_content: JustifyContent::Center,
                                    align_items: AlignItems::Center,
                                    border_radius: BorderRadius::all(px(KEY_GAP)),
                                    ..default()
                                },
                                BackgroundColor(if chosen { TEXT_GOLD } else { KEY }),
                            ))
                            .with_children(|face| {
                                let lit = key == Key::Shift && entry.shift;
                                let color = match (chosen, lit) {
                                    (true, _) => Color::BLACK,
                                    (false, true) => Color::WHITE,
                                    (false, false) => TEXT_GOLD,
                                };
                                face.spawn(text(label, color));
                            });
                        }
                    });
                }
            });
        })
        .id();
    vec![camera, root]
}

/// What a key says, and whether it is one of the wide ones of the last row.
fn label(entry: &TextEntry, key: Key) -> (String, bool) {
    use paragon_core::i18n::tr;
    match key {
        Key::Letter(c) => (c.to_string(), false),
        Key::Shift => ("Shift".into(), true),
        Key::Letters => (entry.next_letters(), true),
        Key::Space => (tr("Space").into_owned(), true),
        Key::Delete => (tr("Delete").into_owned(), true),
        Key::Done => ("OK".into(), true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::ButtonState;
    use paragon_core::gui::controller::{GamepadMovieEvent, button_id};

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<SharedTree>()
            .init_resource::<ControllerState>()
            .init_resource::<InputState>()
            .add_message::<KeyboardInput>()
            .add_plugins(TextEntryPlugin);
        app
    }

    fn typed(app: &mut App, key_code: KeyCode, text: Option<&str>) {
        app.world_mut().write_message(KeyboardInput {
            key_code,
            logical_key: bevy::input::keyboard::Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
            state: ButtonState::Pressed,
            text: text.map(Into::into),
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
    }

    #[test]
    fn the_pad_and_the_keyboard_type_and_the_movies_hear_nothing_of_it() {
        let mut app = app();
        let tree = app.world().resource::<SharedTree>().clone();
        typed(&mut app, KeyCode::KeyZ, Some("z"));
        app.update();
        tree.lock().open_text_entry();
        app.world_mut().resource_mut::<ControllerState>().movie_events = vec![
            GamepadMovieEvent::released(button_id::START),
            GamepadMovieEvent::pressed(button_id::BOTTOM_ACTION),
        ];
        typed(&mut app, KeyCode::KeyU, Some("u"));
        app.update();
        let text = tree.lock().controller.text_entry.as_ref().map(|e| e.text.clone());
        assert_eq!(
            text.as_deref(),
            Some("Qu"),
            "what was typed before it came up is not in it"
        );
        assert_eq!(
            app.world().resource::<ControllerState>().movie_events,
            [GamepadMovieEvent::released(button_id::START)]
        );
        assert!(app.world().resource::<InputState>().modes.is_pushed(Group::Console));
        assert!(!app.world().resource::<DrawnKeyboard>().nodes.is_empty());

        typed(&mut app, KeyCode::Enter, None);
        app.update();
        assert_eq!(tree.lock().get("GUI.ConsoleString").as_deref(), Some("Qu"));
        assert!(
            app.world().resource::<ControllerState>().entering_text,
            "Enter is not the movies'"
        );
        app.update();
        assert!(!app.world().resource::<ControllerState>().entering_text);
        assert!(!app.world().resource::<InputState>().modes.is_pushed(Group::Console));
        assert!(app.world().resource::<DrawnKeyboard>().nodes.is_empty());
    }
}
