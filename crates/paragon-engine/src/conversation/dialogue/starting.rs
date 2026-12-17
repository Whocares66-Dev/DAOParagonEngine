//! A conversation started: the entry's acts, the speakers arriving, the key that talks.

use crate::conversation::dialogue::StartConversation;
use crate::conversation::dialogue::open_conversation::Dialogue;
use crate::conversation::dialogue::talks::Talks;
use crate::scripting::{Draws, ScriptCache};
use bevy::prelude::*;
use paragon_core::animation::play::RowPlay;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::gui::{ConversationRequest, GameMode, Interface, ModeData};
use paragon_core::scripting::value::OBJECT_INVALID;
use paragon_core::world::ActiveModule;
use paragon_core::world::module::TagIndex;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object_table::{ObjectId, Objects};

/// A step of the dialogue mode's entry the world cannot take itself (`BeginConversation` 0x006913E0,
/// `paragon_core::game_modes::staging::entry_steps`): the creature's movement controller and its animation.
#[derive(Message)]
pub(super) struct EntryAct {
    pub(super) object: u32,
    pub(super) step: paragon_core::game_modes::staging::EntryStep,
}

/// The entry's steps done, in the order they came: the controlled creature's controller to state 0
/// (`MovementController::SetState(0)` 0x00A63800, whose animation controller plays its own stop, `Walker::drop_walk`),
/// the owner idle at once (`MovementController:: HardStop` 0x00A63AF0,
/// [`hard_stop`](crate::scripting::performer::hard_stop), which also cuts the clips), the owner in its pause with the
/// weight jumping (blend -1.0), then turned on its feet toward the partner (`SetDesiredFacing` 0x00A638B0: the standing
/// turn, no snap, walk.rs plays it).
pub(super) fn entry_acts(
    mut commands: Commands,
    mut acts: MessageReader<EntryAct>,
    mut rows: MessageWriter<RowPlay>,
    mut creatures: Query<(Entity, &mut crate::world::level::Walker), With<crate::scripting::performer::Performer>>,
    objects: crate::scripting::ObjectDrawings,
) {
    use paragon_core::game_modes::staging::EntryStep;
    for act in acts.read() {
        match act.step {
            EntryStep::PlayPause => {
                rows.write(RowPlay {
                    blend: paragon_core::animation::play::BLEND_AT_ONCE,
                    object: act.object,
                    row: 1,
                });
            }
            EntryStep::StopControlled | EntryStep::HardStop | EntryStep::Face(_) => {
                let Some((entity, mut walker)) = objects.entity(act.object).and_then(|e| creatures.get_mut(e).ok())
                else {
                    continue;
                };
                match act.step {
                    EntryStep::Face(way) => walker.turning = Some(way),
                    // `MovementController::SetState(0)` alone (0x006913E0, step 5): the controller idle with its target
                    // and speed zeroed, and the animation controller told, which plays its own stop; no clip is cut
                    // (`Walker::drop_walk`).
                    EntryStep::StopControlled => {
                        crate::scripting::performer::stops::state_zero(&mut walker);
                    }
                    _ => crate::scripting::performer::stops::hard_stop(&mut commands, entity, &mut walker),
                }
            }
            // The world's: done where the conversation starts.
            EntryStep::ClearCommands => {}
        }
    }
}

/// The dialogue mode's entry: the conversations asked for this frame filed with the game mode controller
/// (`SetGameMode(4, 1, data)`, `World::ask_conversation`), a script's slideshow with them (`World::ask_slideshow`), for
/// the controller's next update to take (`AcceptData` 0x0068FDA0 and `Enter` 0x0068FE40, the start line played under
/// mode 4: [`crate::conversation::mode_host::ModeHost`]).
pub(super) fn start(
    mut starts: MessageReader<StartConversation>,
    mode: Option<(ResMut<GameModeController>, ResMut<Interface>)>,
    talk_parts: Option<(Res<crate::world::level::Install>, Res<ScriptCache>, Res<Talks>)>,
) {
    let (Some((mut controller, mut interface)), Some(_)) = (mode, talk_parts) else {
        return;
    };
    let asked = starts.read().map(|s| ConversationRequest {
        owner: s.owner,
        other: s.other,
        tag: s.tag.clone(),
        file: s.file.clone(),
        forced: s.forced,
    });
    let slideshow = if interface.slideshow.is_some() {
        interface.slideshow.take().map(|file| ConversationRequest {
            owner: OBJECT_INVALID,
            other: OBJECT_INVALID,
            tag: String::new(),
            file,
            forced: true,
        })
    } else {
        None
    };
    for request in asked.chain(slideshow) {
        controller.set_game_mode(GameMode::Dialog, true, Some(ModeData::Conversation(request)));
    }
}

/// The steps of `BeginConversation` (0x006913E0) that move creatures, which the switch's enter has just made
/// (`GameModeDialog::Enter` 0x0068FE40, inside `SwitchMode` at 0x00641F9A), passed on in the same frame, before the
/// client pass moves anyone (`ClientAIMaster::Update` at 0x00641FC0): the owner's `HardStop` and turn come before its
/// walker steps.
pub(super) fn pass_on_entry_acts(mut dialogue: ResMut<Dialogue>, mut entry: MessageWriter<EntryAct>) {
    if !dialogue.mode.has_entry_acts() {
        return;
    }
    for (object, step) in dialogue.mode.take_entry_acts() {
        entry.write(EntryAct { object, step });
    }
}

/// T: the nearest creature with a conversation within 4 m of the camera. Paragon's own key for trying conversations,
/// not the game's. The rules read for whom ([`ask_talk`] files the start).
pub(super) fn talk_key(
    keys: Res<ButtonInput<KeyCode>>,
    dialogue: Res<Dialogue>,
    cameras: Query<&GlobalTransform, With<crate::render::render_path::PathCamera>>,
    creatures: Query<(&Draws, &GlobalTransform), With<Name>>,
    objects: Query<(&ObjectId, &Object)>,
    module: Option<Res<ActiveModule>>,
) -> Option<StartConversation> {
    module?;
    if dialogue.is_playing() || !keys.just_pressed(KeyCode::KeyT) {
        return None;
    }
    let eye = cameras.iter().next().map(GlobalTransform::translation)?;
    let nearest = creatures
        .iter()
        .filter_map(|(draws, at)| {
            let (&ObjectId(id), object) = objects.get(draws.0).ok()?;
            object
                .dialog
                .is_set()
                .then(|| (id, at.translation().distance(eye), object))
        })
        .filter(|(_, d, _)| *d < 4.0)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((id, _, object)) = nearest {
        Some(StartConversation {
            owner: id,
            other: OBJECT_INVALID,
            tag: object.tag.clone(),
            file: object.dialog.conversation.clone(),
            forced: false,
        })
    } else {
        info!("no one to talk to within 4 m");
        None
    }
}

/// PARAGON_TALK="tag": that creature's conversation, 3 s in, read from the rules ([`ask_talk`] files the start).
pub(super) fn test_talk(
    time: Res<Time>,
    mut done: Local<bool>,
    settings: Option<Res<crate::settings::Settings>>,
    module: Option<Res<ActiveModule>>,
    tags: Option<Res<TagIndex>>,
    ids: Option<Res<Objects>>,
    objects: Query<&Object>,
) -> Option<StartConversation> {
    module?;
    let tags = tags?;
    let ids = ids?;
    if *done || time.elapsed_secs() < 3.0 {
        return None;
    }
    *done = true;
    let tag = settings.as_ref()?.startup.talk.as_deref()?;
    let Some(object) = tags.nth(tag, 0) else {
        warn!("PARAGON_TALK: no object tagged {tag}");
        return None;
    };
    if let Some(o) = ids
        .entity(object)
        .and_then(|e| objects.get(e).ok())
        .filter(|o| o.dialog.is_set())
    {
        Some(StartConversation {
            owner: object,
            other: paragon_core::scripting::value::OBJECT_INVALID,
            tag: tag.to_owned(),
            file: o.dialog.conversation.clone(),
            forced: false,
        })
    } else {
        warn!("PARAGON_TALK: {tag} has no conversation");
        None
    }
}

/// A conversation [`talk_key`] or [`test_talk`] found, filed for [`start`].
pub(super) fn ask_talk(In(asked): In<Option<StartConversation>>, mut starts: MessageWriter<StartConversation>) {
    if let Some(start) = asked {
        starts.write(start);
    }
}

#[cfg(test)]
mod tests {

    use super::*;
    #[cfg(feature = "gui")]
    use crate::conversation::dialogue::talks::Talks;

    /// #355: a reply's text as AddResponse (0x00690810) gives it, against the install's tables: a Persuade reply (icon
    /// 3, toolset_dlgicons) prefixed "(Persuade) ", an empty one "(Continue.)" after a line with no voice in game, else
    /// nothing, its icon 0 either way.
    #[cfg(feature = "gui")]
    #[test]
    fn a_reply_reads_as_the_engine_builds_it() {
        let Some(index) = crate::test_support::install() else {
            return;
        };
        let talks = Talks::new(index);
        // "What do you know of this place?", Leliana's reply in den211: its text's strref and its icon.
        let (asked_text, asked_icon) = (34700, 3);
        let (text, icon) = talks.reply(asked_text, None, asked_icon, false);
        assert_eq!(icon, 3);
        assert!(text.starts_with("(Persuade) "), "{text}");
        assert!(text.len() > "(Persuade) ".len(), "{text}");
        // An embedded inline reply (e.g. standalone module without .tlk) overrides missing strref.
        let (inline_text, inline_icon) = talks.reply(431_222, Some("Tell me about the thaig."), 0, false);
        assert_eq!((inline_text.as_str(), inline_icon), ("Tell me about the thaig.", 0));
        // A missing strref with no inline text (e.g. PC_GAMER_TALE continue link line 30) resolves to empty,
        // so `text_empty` and `reply` treat it as an empty Continue reply rather than `<id>`.
        assert_eq!(talks.text(431_273), "");
        assert_eq!(talks.reply(431_273, None, 0, true), ("(Continue.)".to_owned(), 0));
        assert_eq!(talks.reply(431_273, None, 0, false), (String::new(), 0));
        // A reply with no text, and an icon of its own.
        let (empty_text, empty_icon) = (u32::MAX, 5);
        assert_eq!(
            talks.reply(empty_text, None, empty_icon, true),
            ("(Continue.)".to_owned(), 0)
        );
        assert_eq!(talks.reply(empty_text, None, empty_icon, false), (String::new(), 0));
    }

    /// #6 (`BeginConversation` 0x006913E0): the controlled creature's entry step is `MovementController::SetState(0)`,
    /// which leaves the stop clip to the animation controller; the owner's is a `HardStop` (0x00A63AF0), which zeroes
    /// the movement tree's weights (`ZeroTreeWeights` 0x00A69CF0) and leaves the stop row named (+0x60) as `SetState`
    /// does.
    #[test]
    fn the_controlled_creature_is_set_to_state_zero_and_the_owner_hard_stopped() {
        use crate::scripting::performer::Performer;
        use crate::world::level::Walker;
        use paragon_core::ai::movement::Motion;
        use paragon_core::game_modes::staging::EntryStep;
        let mut app = App::new();
        paragon_core::world::World::install(app.world_mut());
        app.add_message::<EntryAct>()
            .add_message::<RowPlay>()
            .add_systems(Update, entry_acts);
        let running = || {
            let mut walker = Walker {
                controller: paragon_core::ai::movement::movement_controller::MovementController {
                    motion: Motion::Moving,
                    speed: 1.0,
                    running: true,
                    ..Default::default()
                },
                ..Default::default()
            };
            // A clip outside the loop rows names its stop in any mode (0x00A6C1CB); the walk's weights stand.
            walker.anim.on_anim_event(
                paragon_core::animation::clip_events::ClipEventKind::MovementSetTransition,
                "",
                |row| row == 0,
                |_| 4,
            );
            walker.anim.set_move_weights(true, 0.0, None, None);
            walker
        };
        // A creature of the rules' world, drawn running: its id and its drawing.
        let creature = |app: &mut App| {
            let id = {
                let w = paragon_core::world::World::from_ecs_mut(app.world_mut());
                let area = w.module();
                w.add(
                    paragon_core::world::state::object::ObjectType::Creature,
                    "c",
                    "",
                    area,
                    paragon_core::math::Vec3::ZERO,
                )
            };
            let drawing = crate::scripting::objects::spawn_drawing(
                app.world_mut(),
                id,
                (
                    Performer::new(bevy::animation::graph::AnimationNodeIndex::new(0), Default::default()),
                    running(),
                ),
            );
            (id, drawing)
        };
        let ((controlled_id, controlled), (owner_id, owner)) = (creature(&mut app), creature(&mut app));
        app.world_mut().write_message(EntryAct {
            object: controlled_id,
            step: EntryStep::StopControlled,
        });
        app.world_mut().write_message(EntryAct {
            object: owner_id,
            step: EntryStep::HardStop,
        });
        app.update();
        let walker = |app: &App, e: Entity| {
            let w = app.world().get::<Walker>(e).unwrap();
            (w.motion, w.speed, w.anim.stop_row(), w.anim.weights().is_some())
        };
        assert_eq!(
            walker(&app, controlled),
            (Motion::Idle, 0.0, 4, true),
            "state 0, its stop clip left"
        );
        assert_eq!(
            walker(&app, owner),
            (Motion::Idle, 0.0, 4, false),
            "a hard stop zeroes the tree's weights"
        );
    }
}
