//! A conversation started: the entry's acts, the speakers arriving, the key that talks.

use crate::audio::{Speak, Voices};
use crate::conversation::dialogue::StartConversation;
use crate::conversation::dialogue::barks::{Bark, BarkClearer, BarkOut, BarkStart, BarkVoice, begin_bark};
use crate::conversation::dialogue::lines::line;
use crate::conversation::dialogue::open_conversation::{Dialogue, OpenAt, Playing, close, end_action, with_run};
use crate::conversation::dialogue::rules_host::{Installed, Runner, run_action};
use crate::conversation::dialogue::talks::{Talks, dialog_tags, lines_of};
use crate::scripting::{ScriptCache, ScriptObject, ScriptWorld};
use bevy::prelude::*;
use daolib_sys::Conversation;
use paragon_core::conversation as rules;
use paragon_core::conversation::participants::erase;
use rules::playing::ClearBarks;
use std::collections::HashSet;

/// A step of the dialogue mode's entry the world cannot take itself (`BeginConversation` 0x006913E0, `paragon_core::game_modes::staging::entry_steps`):
/// the creature's movement controller and its animation.
#[derive(Message)]
pub(super) struct EntryAct {
    object: u32,
    step: paragon_core::game_modes::staging::EntryStep,
}

/// The entry's steps done, in the order they came: the controlled creature's controller to state 0 (`MovementController::SetState(0)`
/// 0x00A63800, whose animation controller plays its own stop, `Walker::drop_walk`), the owner idle at once (`MovementController::
/// HardStop` 0x00A63AF0, [`hard_stop`](crate::scripting::performer::hard_stop), which also cuts the clips), the owner in its pause with the weight jumping (blend -1.0), then turned on its feet toward the
/// partner (`SetDesiredFacing` 0x00A638B0: the standing turn, no snap, walk.rs plays it).
pub(super) fn entry_acts(
    mut commands: Commands,
    mut acts: MessageReader<EntryAct>,
    mut rows: MessageWriter<crate::scripting::performer::play_rows::PlayRowNow>,
    mut creatures: Query<(
        Entity,
        &ScriptObject,
        &mut crate::scripting::performer::Performer,
        &mut crate::world::level::Walker,
    )>,
) {
    use paragon_core::game_modes::staging::EntryStep;
    for act in acts.read() {
        match act.step {
            EntryStep::PlayPause => {
                rows.write(crate::scripting::performer::play_rows::PlayRowNow {
                    object: act.object,
                    row: 1,
                });
            }
            EntryStep::StopControlled | EntryStep::HardStop | EntryStep::Face(_) => {
                let Some((entity, _, mut performer, mut walker)) = creatures.iter_mut().find(|c| c.1.0 == act.object)
                else {
                    continue;
                };
                match act.step {
                    EntryStep::Face(way) => walker.turning = Some(way),
                    // `MovementController::SetState(0)` alone (0x006913E0, step 5): the controller idle with its target and speed
                    // zeroed, and the animation controller told, which plays its own stop; no clip is cut (`Walker::drop_walk`).
                    EntryStep::StopControlled => {
                        crate::scripting::performer::stops::state_zero(&mut performer, &mut walker);
                    }
                    _ => crate::scripting::performer::stops::hard_stop(
                        &mut commands,
                        entity,
                        &mut performer,
                        &mut walker,
                    ),
                }
            }
            // The world's: done where the conversation starts.
            EntryStep::ClearCommands => {}
        }
    }
}

/// Shows an NPC line and goes on past the ones not shown (core's `Playing::arrive`: `PlayLine` 0x007F1EF0 and OfferReplies'
/// pass-through, 0x007F1E78). False ends the conversation. A line that made the conversation ambient stops here: it goes
/// on as a bark (`Playing::ambient`, the caller's to hand over).
pub(super) fn arrive(run: &mut Runner<'_>, playing: &mut Playing, npc: u32, barks: &mut dyn ClearBarks) -> bool {
    let lines = lines_of(&playing.conversation);
    let state = &mut playing.state;
    with_run(run, |run| state.arrive(run, &lines, npc, barks))
}

/// Its ambient clears are what ClearAmbientDialogs (0x006510F0) asked: `Clear` 0x006FF8E0 ends each bark the creature is in.
pub(super) fn start(
    mut commands: Commands,
    mut starts: MessageReader<StartConversation>,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<ScriptCache>,
    talks: Res<Talks>,
    voices: Res<Voices>,
    mut speak: MessageWriter<Speak>,
    mut dialogue: ResMut<Dialogue>,
    barks: Query<(Entity, &Bark)>,
    mut bark_voice: BarkVoice,
    mut open_at: ResMut<OpenAt>,
    mut rows: MessageWriter<crate::scripting::performer::play_rows::PlayRow>,
    mut entry: MessageWriter<EntryAct>,
    mut tags: Local<Vec<(String, String)>>,
) {
    if tags.is_empty() {
        *tags = dialog_tags(&install.0);
    }
    // The game-mode queue (0x00641220 inserts at the front, 0x00640C60 takes the back): first in, first out, and a
    // dialogue request waits while one is pending or playing (0x00640C80); its start line is chosen when it is taken
    // (Conversation::Start, 0x007F2210), with none that passes, or an ambient one, it is dropped and the next is taken.
    // DAOLib 56d70f6: dev/TURN_BASED.md:538 ("A second conversation waits for the first, and is tested again then"),
    // the first-in-first-out correction at TURN_BASED.md:485 and CUTSCENES.md:288. Sloth asks twice because the first
    // line's action clears SLOTH_SURRENDERS, whose SET case (bhm600pt_harrowing) calls UT_Talk again.
    // The request goes on the controller's one stack with the cuts' (World::ask_conversation): a script's cutscene or a
    // conversation takes no request until it ends (DAOLib dev/CUTSCENES.md "Who takes it"), so it waits there, and the
    // take hands it back here when it comes to it, mode unchanged until its start is accepted.
    for s in starts.read() {
        world.0.ask_conversation(paragon_core::gui::ConversationRequest {
            owner: s.owner,
            other: s.other,
            tag: s.tag.clone(),
            file: s.file.clone(),
            forced: s.forced,
        });
    }
    // Barks ended this frame (their despawns wait for the frame's end), so none has its end action run twice.
    let mut ended = HashSet::new();
    while dialogue.0.is_none() {
        let Some(s) = world.0.conversation.take() else { break };
        let mut scripts = Installed {
            install: &install.0,
            cache: &mut cache,
            talks: Some(&talks),
        };
        let mut run = Runner {
            world: &mut world,
            scripts: &mut scripts,
            talks: &talks,
            owner: s.owner,
            passed: 0,
        };
        let file = s.file.strip_suffix(".dlg").unwrap_or(&s.file);
        // `Conversation::Open` (0x007EF310): no name, no resource, or no conversation header opens nothing.
        let Some(bytes) = rules::open(&s.file, |resource| install.0.read(resource).ok()) else {
            warn!("conversation {file:?}: does not open (no name, no resource or no conversation header)");
            run.world.0.refuse_conversation();
            continue;
        };
        let conversation = match Conversation::parse(&bytes) {
            Ok(c) => c,
            Err(e) => {
                warn!("conversation {file}: {e}");
                run.world.0.refuse_conversation();
                continue;
            }
        };
        let end_of = end_action(&conversation);
        let mut once = HashSet::new();
        // Conversation::Start (0x007F2210) through AcceptData (0x0068FDA0): the probe finds the opening line
        // (`paragon_core::conversation::probe_start`), the lines it passes over spoken on the way. Refused (no start line,
        // a failed action, or worded replies under a line passed over), the conversation is deleted and its end action runs
        // (a forced one's enter plays no line either: `PlayStartLine` fails and the mode ends at once).
        let probe = match open_at.0.take() {
            Some(at) => rules::StartProbe::Opening(at),
            None => {
                let starts = conversation.starts.clone();
                rules::probe_start(
                    &mut run.world.0,
                    &mut *run.scripts,
                    s.owner,
                    &lines_of(&conversation),
                    &starts,
                    &mut once,
                    &mut run.passed,
                    |t| talks.text(t).is_empty(),
                )
            }
        };
        let start = match probe {
            rules::StartProbe::Opening(first) => Some(first),
            rules::StartProbe::Refused if !s.forced => {
                info!("conversation {file}: refused at its start");
                run_action(&mut run, &end_of, false);
                run.world.0.refuse_conversation();
                continue;
            }
            // Forced (a slideshow's): accepted all the same (0x0068FDE3), with no start line (+0x3C -1), so the enter's
            // PlayStartLine fails (0x007F2447).
            rules::StartProbe::Refused => {
                info!("slideshow {file}: no start line");
                None
            }
        };
        // An ambient opening plays as a bark and refuses dialogue mode (`Start` answers !IsLineAmbient, 0x007F2342; DAOLib
        // 034173c: PLOTS.md:35 and TURN_BASED.md:538, where the surrender asks twice and the second plays as a bark), so the
        // next request is taken at once. A forced one (the slideshow's) is accepted all the same (0x0068FDE3), and its enter's
        // line then makes it ambient (`show_line`). Either way the start line is played (`PlayStartLine` 0x007F2370, core's
        // `Playing::play_start_line`): by the mode's enter (0x0068FE81) once the mode is entered, or by `AcceptData` itself
        // (0x0068FDF1) before it refuses the mode (+0x2BC, 0x0068FE2C).
        let ambient_opening =
            start.is_some_and(|first| !s.forced && line(&conversation, first).is_some_and(|l| l.ambient));
        let mut playing = Playing::new(
            s.owner,
            &s.tag,
            file,
            conversation,
            start.unwrap_or(0),
            once,
            s.forced,
            end_of,
        );
        playing.state.other = s.other; // `Conversation::Open`, 0x007EF358
        if !ambient_opening {
            // Dialogue mode (4), forced, as the engine's own switch is. A start line that fails ends the mode at once (Enter
            // 0x0068FE40: +0x2BC), and the next take leaves it, which deletes the conversation (its end action, `close`).
            run.world.0.enter_conversation();
        }
        let going_on = {
            let mut clearer = BarkClearer {
                commands: &mut commands,
                voice: &mut bark_voice,
                barks: &barks,
                ended: &mut ended,
            };
            let lines = lines_of(&playing.conversation);
            let state = &mut playing.state;
            with_run(&mut run, |run| state.play_start_line(run, &lines, start, &mut clearer))
        };
        let bark = if ambient_opening {
            // The opening line made it ambient (`PlayLine`'s ambient switch): not the mode's, so its participants are not
            // frozen, and it is handed to the ambient manager with the line's switches done.
            run.world.0.refuse_conversation();
            erase(&mut run.world.0, &playing.participants.ids());
            BarkStart {
                owner: s.owner,
                other: playing.state.other,
                owner_tag: s.tag.clone(),
                file: playing.state.file,
                conversation: playing.conversation,
                line: playing.state.line,
                once: playing.state.once,
                end: playing.end,
                act: false,
                participants: playing.state.participants.ids(),
            }
        } else {
            if !going_on {
                close(&mut run, &mut playing);
                continue;
            }
            if playing.begin_due {
                playing.begin_due = false;
                // The rest of the mode's begin (BeginConversation 0x006913E0): the controlled creature stops, and the owner's
                // commands are cleared, it plays its pause, stops and turns to the camera partner.
                let controlled = paragon_core::game::party::selection::controlled(&run.world.0);
                let hero = run.world.0.hero();
                let partner = paragon_core::game_modes::staging::partner_is(
                    controlled,
                    s.owner,
                    hero,
                    paragon_core::scripting::value::OBJECT_INVALID,
                );
                let at = |id: u32| {
                    run.world
                        .0
                        .get(id)
                        .filter(|o| o.kind == paragon_core::world::state::object::ObjectType::Creature)
                        .map(|o| o.position)
                };
                let steps = paragon_core::game_modes::staging::entry_steps(
                    run.world.0.get(controlled).is_some(),
                    at(s.owner),
                    at(partner),
                );
                for step in steps {
                    match step {
                        paragon_core::game_modes::staging::EntryStep::StopControlled => {
                            entry.write(EntryAct {
                                object: controlled,
                                step,
                            });
                        }
                        paragon_core::game_modes::staging::EntryStep::ClearCommands => {
                            run.world.0.clear_all_commands(s.owner)
                        }
                        _ => {
                            entry.write(EntryAct { object: s.owner, step });
                        }
                    }
                }
            }
            if playing.ambient {
                // The start line made it ambient (a forced conversation's): dialogue mode left without deleting it
                // (EndConversation 0x0068F640), its participants no longer frozen, and handed to the ambient manager.
                erase(&mut run.world.0, &playing.participants.ids());
                run.world.0.mark_dialogue_finished();
                run.world.0.switch_mode_now();
                BarkStart {
                    owner: s.owner,
                    other: playing.state.other,
                    owner_tag: s.tag.clone(),
                    file: playing.state.file,
                    conversation: playing.conversation,
                    line: playing.state.line,
                    once: playing.state.once,
                    end: playing.end,
                    act: false,
                    participants: playing.state.participants.ids(),
                }
            } else {
                info!("conversation {file} with {}", s.tag);
                dialogue.1.enter();
                dialogue.0 = Some(playing);
                continue;
            }
        };

        info!("bark {file} by {}", s.tag);
        let mut out = BarkOut {
            commands: &mut commands,
            voice: &mut bark_voice,
            voices: &voices,
            speak: &mut speak,
            rows: &mut rows,
            tags: &tags,
        };
        begin_bark(&mut out, &mut run, &barks, &mut ended, bark);
    }
}

/// The conversations the scripts asked for (BeginConversation, whose command has found the name and opened it:
/// `conversation_to_open`, `Data::conversation_opens`), its owner the target; and BeginSlideshow's, owned by no one and forced.
pub(super) fn asked(mut world: ResMut<ScriptWorld>, mut starts: MessageWriter<StartConversation>) {
    if let Some(file) = world.0.interface.slideshow.take() {
        _ = starts.write(StartConversation {
            owner: paragon_core::scripting::value::OBJECT_INVALID,
            other: paragon_core::scripting::value::OBJECT_INVALID,
            tag: String::new(),
            file,
            forced: true,
        });
    }
    for (initiator, target, file) in std::mem::take(&mut world.0.conversations) {
        let tag = world.0.get(target).map(|o| o.tag.clone()).unwrap_or_default();
        _ = starts.write(StartConversation {
            owner: target,
            // `Create(target, initiator, name, 0)` (0x0068CEE0 from 0x006976B0) -> `Open` (0x007EF358): +0x2C.
            other: initiator,
            tag,
            file,
            forced: false,
        });
    }
}

/// T: the nearest creature with a conversation within 4 m of the camera. Paragon's own key for trying conversations,
/// not the game's.
pub(super) fn talk_key(
    keys: Res<ButtonInput<KeyCode>>,
    dialogue: Res<Dialogue>,
    cameras: Query<&GlobalTransform, With<crate::render::render_path::PathCamera>>,
    creatures: Query<(&ScriptObject, &GlobalTransform), With<Name>>,
    world: Res<ScriptWorld>,
    mut starts: MessageWriter<StartConversation>,
) {
    if dialogue.0.is_some() || !keys.just_pressed(KeyCode::KeyT) {
        return;
    }
    let Some(eye) = cameras.iter().next().map(GlobalTransform::translation) else {
        return;
    };
    let nearest = creatures
        .iter()
        .filter_map(|(o, at)| {
            let file = rules::conversation_resref(&world.0, o.0)?;
            Some((o, at.translation().distance(eye), file))
        })
        .filter(|(_, d, _)| *d < 4.0)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    match nearest {
        Some((o, _, file)) => {
            let tag = world.0.get(o.0).map(|o| o.tag.clone()).unwrap_or_default();
            starts.write(StartConversation {
                owner: o.0,
                other: paragon_core::scripting::value::OBJECT_INVALID,
                tag,
                file: file.to_owned(),
                forced: false,
            });
        }
        None => info!("no one to talk to within 4 m"),
    }
}

/// PARAGON_TALK="tag": that creature's conversation, 3 s in.
pub(super) fn test_talk(
    time: Res<Time>,
    mut done: Local<bool>,
    world: Res<ScriptWorld>,
    mut starts: MessageWriter<StartConversation>,
) {
    if *done || time.elapsed_secs() < 3.0 {
        return;
    }
    *done = true;
    let Ok(tag) = std::env::var("PARAGON_TALK") else { return };
    let Some(object) = world.0.by_tag(&tag, 0) else {
        warn!("PARAGON_TALK: no object tagged {tag}");
        return;
    };
    match rules::conversation_resref(&world.0, object) {
        Some(file) => {
            _ = starts.write(StartConversation {
                owner: object,
                other: paragon_core::scripting::value::OBJECT_INVALID,
                tag,
                file: file.to_owned(),
                forced: false,
            })
        }
        None => warn!("PARAGON_TALK: {tag} has no conversation"),
    }
}

#[cfg(test)]
mod tests {

    use super::*;
    #[cfg(feature = "gui")]
    use daolib_sys::ConversationLine;

    /// #355: a reply's text as AddResponse (0x00690810) gives it, against the install's tables: a Persuade reply (icon 3,
    /// toolset_dlgicons) prefixed "(Persuade) ", an empty one "(Continue.)" after a line with no voice in game, else
    /// nothing, its icon 0 either way.
    #[cfg(feature = "gui")]
    #[test]
    fn a_reply_reads_as_the_engine_builds_it() {
        let Some(index) = crate::test_support::install() else {
            return;
        };
        let talks = Talks::new(index);
        // "What do you know of this place?", Leliana's reply in den211.
        let asked = ConversationLine {
            player: true,
            text: 34700,
            icon: 3,
            ..Default::default()
        };
        let (text, icon) = talks.reply(&asked, false);
        assert_eq!(icon, 3);
        assert!(text.starts_with("(Persuade) "), "{text}");
        assert!(text.len() > "(Persuade) ".len(), "{text}");
        let empty = ConversationLine {
            player: true,
            text: u32::MAX,
            icon: 5,
            ..Default::default()
        };
        assert_eq!(talks.reply(&empty, true), ("(Continue.)".to_owned(), 0));
        assert_eq!(talks.reply(&empty, false), (String::new(), 0));
    }

    /// #6 (`BeginConversation` 0x006913E0): the controlled creature's entry step is `MovementController::SetState(0)`, which leaves the
    /// stop clip to the animation controller; the owner's is a `HardStop` (0x00A63AF0), which zeroes the movement tree's weights
    /// (`ZeroTreeWeights` 0x00A69CF0) and leaves the stop row named (+0x60) as `SetState` does.
    #[test]
    fn the_controlled_creature_is_set_to_state_zero_and_the_owner_hard_stopped() {
        use crate::scripting::performer::{Performer, play_rows::PlayRowNow};
        use crate::world::level::Walker;
        use paragon_core::ai::movement::Motion;
        use paragon_core::game_modes::staging::EntryStep;
        let mut app = App::new();
        app.add_message::<EntryAct>()
            .add_message::<PlayRowNow>()
            .add_systems(Update, entry_acts);
        let running = || Walker {
            controller: paragon_core::ai::movement::movement_controller::MovementController {
                motion: Motion::Moving,
                speed: 1.0,
                stop_row: 4,
                running: true,
                weights: Some(paragon_core::ai::movement::MoveTweens::default()),
                ..Default::default()
            },
            ..Default::default()
        };
        let creature = |app: &mut App, id: u32| {
            app.world_mut()
                .spawn((
                    ScriptObject(id),
                    Performer::new(bevy::animation::graph::AnimationNodeIndex::new(0), Default::default()),
                    running(),
                ))
                .id()
        };
        let (controlled, owner) = (creature(&mut app, 7), creature(&mut app, 8));
        app.world_mut().write_message(EntryAct {
            object: 7,
            step: EntryStep::StopControlled,
        });
        app.world_mut().write_message(EntryAct {
            object: 8,
            step: EntryStep::HardStop,
        });
        app.update();
        let walker = |app: &App, e: Entity| {
            let w = app.world().get::<Walker>(e).unwrap();
            (w.motion, w.speed, w.stop_row, w.weights.is_some())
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
