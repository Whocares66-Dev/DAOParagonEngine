//! Barks: a creature's line said over its head, begun, cleared, saved and restored.

use crate::audio::{Hush, Speak, VoiceSlot, Voices};
use crate::conversation::dialogue::lines::{advance, end_entry, line};
use crate::conversation::dialogue::open_conversation::end_action;
use crate::conversation::dialogue::rules_host::{CheckRef, Installed, LineRef, Runner, run_action};
use crate::conversation::dialogue::talks::{Talks, dialog_tags, voice_of};
use crate::scripting::{ScriptCache, ScriptObject, ScriptWorld};
use bevy::prelude::*;
use daolib_sys::{Conversation, ConversationLine, PlotCheck};
use paragon_core::conversation as rules;
use paragon_core::conversation::bark_seconds;
use rules::BarkLine;
use rules::playing::ClearBarks;
use std::collections::HashSet;

/// A bark under way: its text over its speaker, the line shown and when it ends.
#[derive(Component)]
pub(crate) struct Bark {
    /// Its entry in the ambient manager (`AmbientDialogEntry`, `paragon_core::conversation::BarkEntry`): the owner, the
    /// speaker, the conversation's name, the line's text, the seconds left of the line, and whether the speaker's animation
    /// reverts at the line's end; what a save keeps of it (list 16530).
    pub(super) entry: rules::BarkEntry,
    /// Its conversation's other party (`Conversation` +0x2C, core's `Playing::other`): who listens to a line with no
    /// listener of its own (`LineListener` 0x007F02F0), and whose look-at the entry's end clears with the owner's.
    pub(super) other: u32,
    pub(super) owner_tag: String,
    pub(super) conversation: Conversation,
    pub(super) line: u32,
    /// The line is voiced: the floaty layer shows a voiced line's text only with the subtitles above 1 (PlayLine 0x006FE4A0).
    pub(super) voiced: bool,
    /// The lines spoken that show once in a conversation (Visibility 1).
    pub(super) once: HashSet<u32>,
    /// Its conversation's count of lines passed over in a row (+0x90): `PlayLine` adds one for a line with no text
    /// (0x007F2139) and sets it to 0 for a line the manager took (0x007F212D); `IsLineAvailable` fails from 1000.
    pub(super) passed: u32,
    /// Its conversation's end action, run as the bark goes (finished or replaced).
    pub(super) end: PlotCheck,
    /// Its conversation's participants (`Conversation` +0x70): the owner and each line's speaker, which `Clear` and `Arm`
    /// match an entry by (`rules::bark_of`).
    pub(super) participants: Vec<u32>,
}

#[cfg_attr(not(feature = "gui"), allow(dead_code))]
impl Bark {
    /// The line spoken, its speaker, and whether it is voiced: what the floaty layer shows of it (floaty.rs).
    pub(crate) fn line(&self) -> u32 {
        self.line
    }

    pub(crate) fn speaker(&self) -> u32 {
        self.entry.speaker
    }

    pub(crate) fn voiced(&self) -> bool {
        self.voiced
    }

    /// The two whose look-ats its entry's end clears (`EndEntry` 0x006FF020): the entry's key, its conversation's owner
    /// (0x006FF0F3), and the conversation's other party (+0x2C, 0x006FF115).
    pub(super) fn look_ats(&self) -> (u32, u32) {
        (self.entry.owner, self.other)
    }

    /// `PlayLine`'s look-ats (0x006FE4A0 at 0x006FE7CB) for its line `l` spoken by `speaker`: the listener `RequestLine` was
    /// given (`LineListener` 0x007F02F0 at 0x007F2085: the line's Listener tag resolved against the owner, else the
    /// conversation's other party), and the two turned to each other (core's `play_line_look_ats`).
    fn play_line_look_ats(
        world: &mut paragon_core::world::World,
        owner: u32,
        other: u32,
        speaker: u32,
        l: &ConversationLine,
    ) {
        let listener = rules::listener_of(world, owner, &l.listener, other);
        rules::play_line_look_ats(world, speaker, listener);
    }
}

/// A conversation handed to the ambient manager (StartAmbient 0x006FF9E0): its owner, the line it is at, and whether
/// that line's switches and action are still to be done (a saved bark's line, restored by `Update` 0x006FF570 through
/// `PlayStartLine` 0x007F2370; a line reached in PlayLine, the opening one included, has had them).
pub(super) struct BarkStart {
    pub(super) owner: u32,
    /// Its conversation's other party (+0x2C, core's `Playing::other`).
    pub(super) other: u32,
    pub(super) owner_tag: String,
    /// The conversation's resource name, as a save keeps the bark.
    pub(super) file: String,
    pub(super) conversation: Conversation,
    pub(super) line: u32,
    pub(super) once: HashSet<u32>,
    pub(super) end: PlotCheck,
    pub(super) act: bool,
    /// Its conversation's participants as it is handed over.
    pub(super) participants: Vec<u32>,
}

/// What a bark's start writes to: its entity, its voice and gesture, its text.
pub(super) struct BarkOut<'a, 'c, 's, 'x, 'y, 'v> {
    pub(super) commands: &'a mut Commands<'c, 's>,
    pub(super) voice: &'a mut BarkVoice<'v>,
    pub(super) voices: &'a Voices,
    pub(super) speak: &'a mut MessageWriter<'x, Speak>,
    pub(super) rows: &'a mut MessageWriter<'y, crate::scripting::performer::play_rows::PlayRow>,
    pub(super) tags: &'a [(String, String)],
}

/// What a bark's end writes: its voice stopped, and the fade of its speaker's face cut where the end says so.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct BarkVoice<'w> {
    pub(super) hush: MessageWriter<'w, Hush>,
    pub(super) cancel: MessageWriter<'w, crate::audio::CancelFadeOut>,
}

/// The barks still live (not in `ended`), as the ambient manager's entries: each one's entity, and the entry `Clear` and
/// `Arm` compare.
fn live_barks<'q>(
    barks: &'q Query<(Entity, &Bark)>,
    ended: &HashSet<Entity>,
) -> (Vec<(Entity, &'q Bark)>, Vec<rules::ActiveBark<'q>>) {
    let live: Vec<(Entity, &Bark)> = barks.iter().filter(|(entity, _)| !ended.contains(entity)).collect();
    let active = live
        .iter()
        .map(|(_, bark)| rules::ActiveBark {
            owner: bark.entry.owner,
            participants: &bark.participants,
            started: bark.entry.started,
        })
        .collect();
    (live, active)
}

/// `Clear` (0x006FF8E0) with `clear`: the barks it takes ended in its order ([`rules::BarkClear::ended`]), each through
/// `EndEntry` (0x006FF020) with the clear's flag: its conversation deleted (`EndEntry` deletes the entry's conversation,
/// `~Conversation` 0x007F0F50), so its end action run, ambient.
fn clear_barks(
    commands: &mut Commands,
    voice: &mut BarkVoice<'_>,
    run: &mut Runner<'_>,
    barks: &Query<(Entity, &Bark)>,
    ended: &mut HashSet<Entity>,
    clear: rules::BarkClear,
) {
    let (live, active) = live_barks(barks, ended);
    for i in clear.ended(&active, &run.world.0.bark_buckets) {
        let (entity, bark) = live[i];
        ended.insert(entity);
        run_action(&mut run.for_owner(bark.entry.owner), &bark.end, true);
        end_entry(commands, voice, &mut run.world.0, entity, bark, clear.cancel_fade);
    }
}

/// The barks the world asked to end (`World::bark_clears`: `ClearAmbientDialogs`, an object destroyed, a creature taken
/// out of its area, a cut's first bind of a participant), each request in order through `Clear` (0x006FF8E0: every one at
/// 0x006FF997, else those of the id, 0x006FF99F and 0x006FF9B4), paused or not: `Clear` is its callers', not the manager's
/// update's. Taken in the frame they were asked in, after the scripts and the cuts.
pub(super) fn clear_asked_barks(
    mut commands: Commands,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<ScriptCache>,
    talks: Res<Talks>,
    barks: Query<(Entity, &Bark)>,
    mut bark_voice: BarkVoice,
) {
    let asked = std::mem::take(&mut world.0.bark_clears);
    if asked.is_empty() {
        return;
    }
    let mut scripts = Installed {
        install: &install.0,
        cache: &mut cache,
        talks: Some(&talks),
    };
    let mut run = Runner {
        world: &mut world,
        scripts: &mut scripts,
        talks: &talks,
        owner: paragon_core::scripting::value::OBJECT_INVALID,
        passed: 0,
    };
    let mut ended = HashSet::new();
    for clear in asked {
        clear_barks(&mut commands, &mut bark_voice, &mut run, &barks, &mut ended, clear);
    }
}

/// The barks under way, as the systems that play a dialogue's lines hold them.
pub(super) struct BarkClearer<'a, 'c, 's, 'qw, 'qs, 'b, 'v> {
    pub(super) commands: &'a mut Commands<'c, 's>,
    pub(super) voice: &'a mut BarkVoice<'v>,
    pub(super) barks: &'a Query<'qw, 'qs, (Entity, &'b Bark)>,
    pub(super) ended: &'a mut HashSet<Entity>,
}

impl ClearBarks for BarkClearer<'_, '_, '_, '_, '_, '_, '_> {
    fn clear_speaker(
        &mut self,
        world: &mut paragon_core::world::World,
        scripts: &mut dyn rules::Scripts,
        speaker: u32,
    ) {
        // `Clear(speaker, 0, 0)`: the face eases to rest (0x006FF0B0 with the flag 0).
        let clear = rules::BarkClear::of(speaker, false);
        let (live, active) = live_barks(self.barks, self.ended);
        let order = clear.ended(&active, &world.bark_buckets);
        for i in order {
            let (entity, bark) = live[i];
            self.ended.insert(entity);
            rules::run_action(world, scripts, bark.entry.owner, &CheckRef(&bark.end), true);
            end_entry(self.commands, self.voice, world, entity, bark, clear.cancel_fade); // Clear's EndEntry, 0x006FF9BE
        }
    }
}

/// A bark begun (StartAmbient 0x006FF9E0, keyed by its owner): the barks of its owner cleared (`Clear(owner, 0, 0)`, its
/// first call, [`rules::bark_of`]), its entry made (timer 0, not armed, its time +0x18 now; 0x006FE200), then its line played
/// (core's `play_bark_line`, with `run`'s count of lines passed over, the conversation's): armed, it is shown over its
/// speaker and voiced; refused or not armed, the entry stays, hidden, and the manager's next running update advances it
/// (`Update` 0x006FF570: an entry with +0x2C clear takes dt off its timer, and at 0 or below, with no speaker object to
/// wait on (+4 is -1), calls `Advance(-1)`).
pub(super) fn begin_bark(
    out: &mut BarkOut<'_, '_, '_, '_, '_, '_>,
    run: &mut Runner<'_>,
    barks: &Query<(Entity, &Bark)>,
    ended: &mut HashSet<Entity>,
    b: BarkStart,
) {
    let Some(opening) = line(&b.conversation, b.line).cloned() else {
        return;
    };
    let opening_text_empty = run.talks.text(opening.text).is_empty();
    let mut once = b.once;
    clear_barks(
        out.commands,
        out.voice,
        run,
        barks,
        ended,
        rules::BarkClear::of(b.owner, false),
    );
    // The entry's insert into the manager's map (`StartAmbient` 0x006FF9E0 -> 0x004D5FD0), over the entries the clear left.
    let held = barks.iter().filter(|(e, _)| !ended.contains(e)).count();
    run.world.0.bark_buckets.insert(held);
    let started = run.world.0.now;
    let mut participants = b.participants;
    let live: Vec<(Entity, &Bark)> = barks.iter().filter(|(e, _)| !ended.contains(e)).collect();
    let others: Vec<rules::ActiveBark> = live
        .iter()
        .map(|(_, bark)| rules::ActiveBark {
            owner: bark.entry.owner,
            participants: &bark.participants,
            started: bark.entry.started,
        })
        .collect();
    let mut stopped = Vec::new();
    let opening_ref = LineRef::new(&opening);
    let played = if b.act {
        // A saved bark's line, which the manager's update restores (Update 0x006FF873 -> PlayStartLine 0x007F2370 ->
        // PlayLine): the whole of `PlayLine` for an ambient conversation, its switches at its start (0x007F1FC1) first.
        rules::play_bark_line(
            &mut run.world.0,
            &mut *run.scripts,
            b.owner,
            started,
            b.line,
            &opening_ref,
            opening_text_empty,
            &mut once,
            &mut run.passed,
            &mut participants,
            &others,
            &mut stopped,
        )
    } else {
        // A line reached in a dialogue's `PlayLine`, which has done its start and handed it on (`StartAmbient`): its
        // ambient branch goes on from 0x007F206E.
        rules::request_bark_line(
            &mut run.world.0,
            &mut *run.scripts,
            b.owner,
            started,
            b.line,
            &opening_ref,
            opening_text_empty,
            &mut once,
            &mut run.passed,
            &others,
            &mut stopped,
        )
    };
    let passed = run.passed;
    for i in stopped {
        let (entity, bark) = live[i];
        ended.insert(entity);
        run_action(&mut run.for_owner(bark.entry.owner), &bark.end, true);
        // `EndEntry(other, 1)` (0x006FF32A): its speaker's face at rest at once.
        end_entry(out.commands, out.voice, &mut run.world.0, entity, bark, true);
    }
    if !played.answer {
        info!("bark by {}: its line failed", b.owner_tag);
    }
    let armed = played.armed;
    let speaker = rules::speaker_of(&run.world.0, b.owner, &opening.speaker);
    if armed {
        bark_gesture(out.rows, speaker, &opening);
        Bark::play_line_look_ats(&mut run.world.0, b.owner, b.other, speaker, &opening); // 0x006FE7CB
    }
    // Armed, the line's `_m.fxe` and the bank's `.fev` are asked of the resource manager without waiting (0x006FF456,
    // 0x006FF4D5 `FindNoWait`) and the line plays once `IsReady`; the install's reads here are synchronous, so it is ready at
    // once.
    let voice = armed
        .then(|| voice_of(out.voices, run.world, &b.conversation, &opening))
        .flatten();
    let text = if armed {
        rules::text::plain_line(out.tags, &run.world.0, &run.talks.text(opening.text))
    } else {
        String::new()
    };
    let mut entry = rules::BarkEntry::ambient_dialog_entry(b.owner, b.file, opening.text, started);
    if armed {
        entry.take_line(Some((speaker, opening.revert_animation)));
        entry.timer = bark_seconds(voice.is_some()); // CALL 0x006FFAE7
    }
    let bark = out.commands.spawn((
        Bark {
            entry,
            other: b.other,
            owner_tag: b.owner_tag,
            conversation: b.conversation,
            line: b.line,
            voiced: voice.is_some(),
            once,
            passed,
            end: b.end,
            participants,
        },
        Text::new(text),
        TextFont {
            font_size: bevy::text::FontSize::Px(18.0),
            ..default()
        },
        TextColor(Color::WHITE),
        TextShadow::default(),
        Node {
            position_type: PositionType::Absolute,
            max_width: Val::Px(420.0),
            ..default()
        },
        Visibility::Hidden,
    ));
    if let Some(clip) = voice {
        out.speak.write(Speak {
            slot: VoiceSlot::Bark(bark.id()),
            clip,
            speaker: Some(speaker),
            reverb: String::new(),
            keep_previous: Some(true), // the 1 pushed at 0x006FE6F6
        });
    }
}

/// A bark's line plays its Animation on its speaker as a conversation's does (the ambient manager's line, 0x006FE4A0: the
/// speaker's slot 44 with speed 1.0 and blend -2.0), whether or not the hero is near. Its RevertAnim, kept at +0x24, puts
/// the speaker back in its pause the same way when the line's timer runs out, before the bark goes on (the manager's
/// update, 0x006FF570, then Conversation::Advance).
fn bark_gesture(
    rows: &mut MessageWriter<crate::scripting::performer::play_rows::PlayRow>,
    speaker: u32,
    l: &ConversationLine,
) {
    if let Some(row) = l.animation {
        rows.write(crate::scripting::performer::play_rows::PlayRow {
            object: speaker,
            row: row as i32,
        });
    }
}

/// A bark's line at its end: the first player child that holds taken by itself, answered by its
/// first NPC child that holds, while that is ambient; else the bark ends.
pub(super) fn bark_on(
    mut commands: Commands,
    time: Res<Time>,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<ScriptCache>,
    talks: Res<Talks>,
    voices: Res<Voices>,
    mut speak: MessageWriter<Speak>,
    mut barks: Query<(Entity, &mut Bark, &mut Text)>,
    mut rows: MessageWriter<crate::scripting::performer::play_rows::PlayRow>,
    mut bark_voice: BarkVoice,
    mut tags: Local<Vec<(String, String)>>,
    mut manager: Local<rules::AmbientManager>,
    speaking: Query<&crate::audio::Speaking>,
) {
    if tags.is_empty() {
        *tags = dialog_tags(&install.0);
    }
    // `CAmbientDialogManager::Update` (0x006FF570): while the game is not running every timer is zeroed once, and nothing runs.
    // Not running is paused, or a mode whose slot 0x54 is false (`GameMode::ambient_barks`: explore and combat alone; the
    // dialogue mode's is 0x005C5E80, false, at its vtable 0x00B0E3DC + 0x54), so barks halt while a conversation runs.
    let running = !world.0.paused() && world.0.game_mode_controller.mode().ambient_barks();
    let mut timers: Vec<f32> = barks.iter().map(|(_, b, _)| b.entry.timer).collect();
    let runs = manager.update(running, &mut timers);
    for ((_, mut bark, _), timer) in barks.iter_mut().zip(timers) {
        bark.entry.timer = timer;
    }
    if !runs {
        return;
    }
    let dt = time.delta_secs();
    // The live entries as `Arm` sees the others; the ones it ends this frame are ended after the walk.
    let snapshot: Vec<(Entity, u32, Vec<u32>, f64)> = barks
        .iter()
        .map(|(e, b, _)| (e, b.entry.owner, b.participants.clone(), b.entry.started))
        .collect();
    let mut ended: HashSet<Entity> = HashSet::new();
    let mut stop: Vec<Entity> = Vec::new();
    for (entity, mut bark, mut text) in &mut barks {
        if ended.contains(&entity) {
            continue;
        }
        // The entry's frame (`paragon_core::conversation::bark_tick`; `Update` 0x006FF570 with +0x2C clear, not waiting),
        // the timer less dt, and at 0 or below the speaker's voice asked: a voiced line waits while its voice still sounds
        // (HasVoice at 0x006FF736, IsVoiceFinished at 0x006FF741), its voice being the bark slot's while one is playing.
        let voice_done = bark
            .voiced
            .then(|| !speaking.iter().any(|s| s.0 == VoiceSlot::Bark(entity)));
        // `IsReady` (0x006FE2F0): the install's reads are synchronous, so no load is outstanding.
        let ready = rules::is_ready(&bark.entry, None, false, None);
        let revert = match rules::bark_tick(&mut bark.entry, dt, ready, voice_done) {
            rules::BarkTick::Advance { revert } => revert,
            rules::BarkTick::Wait | rules::BarkTick::PlayLine => continue,
        };
        let owner = bark.entry.owner;
        let mut scripts = Installed {
            install: &install.0,
            cache: &mut cache,
            talks: Some(&talks),
        };
        let mut run = Runner {
            world: &mut world,
            scripts: &mut scripts,
            talks: &talks,
            owner,
            passed: bark.passed,
        };
        if revert {
            rows.write(crate::scripting::performer::play_rows::PlayRow {
                object: bark.entry.speaker,
                row: 1,
            });
        }
        let bark = &mut *bark;
        // Advance(-1) of an ambient conversation (0x007F1910): its first available reply taken by itself, then PlayLine of
        // the NPC line under it, whose answer is Advance's; false ends the entry (`Update` 0x006FF570 calls `EndEntry`).
        let next = advance(&mut run, &bark.conversation, &mut bark.once, bark.line, None, true);
        let next = next.and_then(|n| line(&bark.conversation, n).cloned().map(|l| (n, l)));
        let played = match &next {
            // `PlayLine` of an ambient conversation (core's `play_bark_line`): its switches at its start and its speaker
            // added whatever the line, a line not ambient then failing (0x007F20BC).
            Some((n, l)) => {
                let others: Vec<rules::ActiveBark> = snapshot
                    .iter()
                    .filter(|(e, ..)| !ended.contains(e))
                    .map(|(_, owner, participants, started)| rules::ActiveBark {
                        owner: *owner,
                        participants,
                        started: *started,
                    })
                    .collect();
                let mut stopped = Vec::new();
                let played = rules::play_bark_line(
                    &mut run.world.0,
                    &mut *run.scripts,
                    owner,
                    bark.entry.started,
                    *n,
                    &LineRef::new(l),
                    run.talks.text(l.text).is_empty(),
                    &mut bark.once,
                    &mut bark.passed,
                    &mut bark.participants,
                    &others,
                    &mut stopped,
                );
                let live: Vec<&(Entity, u32, Vec<u32>, f64)> =
                    snapshot.iter().filter(|(e, ..)| !ended.contains(e)).collect();
                for i in stopped {
                    let other = live[i].0;
                    ended.insert(other);
                    stop.push(other);
                }
                bark.line = *n;
                bark.entry.line_text = l.text;
                played
            }
            None => BarkLine::REFUSED,
        };
        if !played.answer {
            // Advance answered false (no line, or PlayLine's false: a line not ambient, its request refused, or its action
            // not run): `Update` 0x006FF570 ends the entry (`EndEntry(entry, 0)` at 0x006FF6DB and 0x006FF7A8), deleting the
            // conversation, its end action run.
            run_action(&mut run, &bark.end, true);
            end_entry(&mut commands, &mut bark_voice, &mut run.world.0, entity, bark, false);
            ended.insert(entity);
            debug!("bark of {} ends", bark.owner_tag);
            continue;
        }
        let Some((_, l)) = next else { continue };
        let armed = played.armed;
        bark.entry
            .take_line(armed.then(|| (rules::speaker_of(&run.world.0, owner, &l.speaker), l.revert_animation)));
        let voice = armed
            .then(|| voice_of(&voices, run.world, &bark.conversation, &l))
            .flatten();
        bark.entry.timer = if armed { bark_seconds(voice.is_some()) } else { 0.0 }; // CALL 0x006FF6C7
        bark.voiced = voice.is_some();
        if let Some(clip) = voice {
            speak.write(Speak {
                slot: VoiceSlot::Bark(entity),
                clip,
                speaker: Some(bark.entry.speaker),
                reverb: String::new(),
                keep_previous: Some(true), // the 1 pushed at 0x006FE6F6
            });
        }
        text.0 = if armed {
            rules::text::plain_line(&tags, &run.world.0, &talks.text(l.text))
        } else {
            String::new()
        };
        if armed {
            bark_gesture(&mut rows, bark.entry.speaker, &l);
            Bark::play_line_look_ats(&mut run.world.0, owner, bark.other, bark.entry.speaker, &l); // 0x006FE7CB
        }
    }
    // The entries `Arm` ended (`EndEntry(other, 1)` at 0x006FF32A): each conversation deleted, its end action run.
    for other in stop {
        let Ok((_, bark, _)) = barks.get(other) else { continue };
        {
            let (owner, end) = (bark.entry.owner, bark.end.clone());
            let mut scripts = Installed {
                install: &install.0,
                cache: &mut cache,
                talks: Some(&talks),
            };
            let mut run = Runner {
                world: &mut world,
                scripts: &mut scripts,
                talks: &talks,
                owner,
                passed: 0,
            };
            run_action(&mut run, &end, true);
        }
        // `EndEntry(other, 1)` (0x006FF32A): its speaker's face at rest at once.
        end_entry(&mut commands, &mut bark_voice, &mut world.0, other, bark, true); // Arm's, 0x006FF32A
    }
}

/// The barks under way as a save keeps them (`CAmbientDialogManager::WriteToSave` 0x006FE900, list 16530): each entry's
/// owner, speaker, conversation and line, in the order they began (INFERRED, #169: the manager's own order is its entry
/// array's, taken as the order of making).
pub(crate) fn saved_barks(world: &bevy::ecs::world::World) -> Vec<daolib_sys::save::SavedBark> {
    let Some(mut query) = world.try_query::<(Entity, &Bark)>() else {
        return Vec::new();
    };
    let mut barks: Vec<(Entity, &Bark)> = query.iter(world).collect();
    barks.sort_by_key(|(e, _)| *e);
    let entries: Vec<rules::BarkEntry> = barks.iter().map(|(_, b)| b.entry.clone()).collect();
    rules::write_barks(&entries)
        .into_iter()
        .map(|b| daolib_sys::save::SavedBark {
            owner: b.owner,
            speaker: b.speaker,
            conversation: b.conversation,
            line: b.line_text,
        })
        .collect()
}

/// The barks a loaded save had under way, made again (`CAmbientDialogManager::ReadFromSave` 0x006FED90 queues them, and the
/// manager's next running `Update` 0x006FF570 takes them in `restore_order`): each its conversation opened for the saved
/// owner, started at the line of the saved text (`Start` with the start strref, then `PlayStartLine`), as a bark. A load
/// lets the barks under way go (the world they ran in is gone). The line is the conversation's first line of that text,
/// a player's or an NPC's ([`rules::start_line_of_text`], `Start` 0x007F2210). INFERRED (#169): the speaker is the line's
/// own (the saved one is `Open`'s other, +0x2C, not given to the line).
pub(super) fn restore_barks(
    mut commands: Commands,
    loaded: Option<Res<crate::save::savegame::LoadedGame>>,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<ScriptCache>,
    talks: Res<Talks>,
    voices: Res<Voices>,
    mut speak: MessageWriter<Speak>,
    barks: Query<(Entity, &Bark)>,
    mut rows: MessageWriter<crate::scripting::performer::play_rows::PlayRow>,
    mut bark_voice: BarkVoice,
    mut queue: Local<Vec<daolib_sys::save::SavedBark>>,
    mut tags: Local<Vec<(String, String)>>,
) {
    if let Some(loaded) = loaded.filter(|l| l.is_changed()) {
        for (entity, _) in &barks {
            commands.entity(entity).despawn();
        }
        let saved = &loaded.save.campaign.ambient_dialogs;
        *queue = rules::restore_order(saved.len())
            .into_iter()
            .map(|i| saved[i].clone())
            .collect();
        return;
    }
    if queue.is_empty()
        || world.0.paused()
        || !world.0.game_mode_controller.mode().ambient_barks()
        || queue.iter().any(|b| world.0.get(b.owner).is_none())
    {
        return;
    }
    if tags.is_empty() {
        *tags = dialog_tags(&install.0);
    }
    let mut ended = HashSet::new();
    for saved in std::mem::take(&mut *queue) {
        let (owner, other, file, text) = rules::restored_start(&rules::BarkSave {
            owner: saved.owner,
            speaker: saved.speaker,
            conversation: saved.conversation.clone(),
            line_text: saved.line,
        });
        let Some(conversation) = file
            .as_deref()
            .and_then(|f| install.0.read(f).ok())
            .and_then(|b| Conversation::parse(&b).ok())
        else {
            warn!("saved bark {}: no conversation", saved.conversation);
            continue;
        };
        let Some(at) = rules::start_line_of_text(conversation.lines.iter().map(|l| l.as_ref().map(|l| l.text)), text)
        else {
            warn!("saved bark {}: no line {text}", saved.conversation);
            continue;
        };
        let mut scripts = Installed {
            install: &install.0,
            cache: &mut cache,
            talks: Some(&talks),
        };
        let mut run = Runner {
            world: &mut world,
            scripts: &mut scripts,
            talks: &talks,
            owner,
            passed: 0,
        };
        let owner_tag = run.world.0.get(owner).map(|o| o.tag.clone()).unwrap_or_default();
        let mut out = BarkOut {
            commands: &mut commands,
            voice: &mut bark_voice,
            voices: &voices,
            speak: &mut speak,
            rows: &mut rows,
            tags: &tags,
        };
        let end = end_action(&conversation);
        let bark = BarkStart {
            owner,
            // `Open(owner, the saved speaker, name)` (0x006FF865): the saved entry's speaker is the conversation's other party.
            other,
            owner_tag,
            file: saved.conversation.trim_end_matches(".dlg").to_owned(),
            conversation,
            line: at,
            once: HashSet::new(),
            end,
            act: true,
            participants: vec![owner],
        };
        begin_bark(&mut out, &mut run, &barks, &mut ended, bark);
    }
}

/// Each bark over its speaker's head, shown while the hero is within 35 m of the speaker: Paragon's own text, where the
/// floaty layer's movie is not played (else its ambient message is the line's, floaty.rs).
pub(super) fn bark_place(
    floaty: Option<Res<crate::ui::FloatyLayerPlayed>>,
    world: Res<ScriptWorld>,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::render::render_path::PathCamera>>,
    speakers: Query<(&ScriptObject, &GlobalTransform)>,
    mut barks: Query<(&Bark, &mut Node, &mut Visibility, &ComputedNode)>,
) {
    let Some((camera, eye)) = cameras.iter().find(|(c, _)| c.is_active) else {
        return;
    };
    for (bark, mut node, mut visibility, computed) in &mut barks {
        if floaty.is_some() {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        }
        let near = rules::near_hero(&world.0, bark.entry.speaker);
        // Over the head: the speaker's place two metres up, in Bevy's axes.
        let head = speakers
            .iter()
            .find(|(o, _)| o.0 == bark.entry.speaker)
            .map(|(_, at)| at.translation() + Vec3::Y * 2.1);
        let shown = near
            .then_some(head)
            .flatten()
            .and_then(|head| camera.world_to_viewport(eye, head).ok());
        match shown {
            Some(at) => {
                let size = computed.size() * computed.inverse_scale_factor();
                node.left = Val::Px(at.x - size.x / 2.0);
                node.top = Val::Px(at.y - size.y);
                if *visibility != Visibility::Inherited {
                    *visibility = Visibility::Inherited;
                }
            }
            None => {
                if *visibility != Visibility::Hidden {
                    *visibility = Visibility::Hidden;
                }
            }
        }
    }
}
