//! Barks as the app plays them: core's bark manager (`paragon_core::conversation::ambient::AmbientDialogs`) run each
//! frame, and what it tells the host played: each line's voice, its text over the speaker, its gesture; each entry's
//! end.

use crate::audio::{Hush, Speak, VoiceSlot, Voices};
use crate::conversation::dialogue::rules_host::talk;
use crate::conversation::dialogue::talks::{Talks, dialog_tags, voice_of};
use crate::scripting::rules as seam;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::conversation::ambient::{AmbientDialogs, BARK_RANGE, BarkEvent, BarkSave};
use paragon_core::game::party::{PartyData, selection};
use paragon_core::world::resources::BarkClears;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::object_table::Objects;

/// The bark manager, core's.
#[derive(Resource, Default)]
pub(crate) struct Barks(pub(crate) AmbientDialogs);

/// A bark's line on screen: the entity its voice and its text are kept by, one an entry.
#[derive(Component)]
pub(crate) struct Bark {
    owner: u32,
    speaker: u32,
    /// The line's text strref, which the floaty layer keys a new line by.
    #[cfg(feature = "gui")]
    line: u32,
    #[cfg(feature = "gui")]
    voiced: bool,
}

#[cfg(feature = "gui")]
impl Bark {
    /// The line spoken, its speaker, and whether it is voiced: what the floaty layer shows of it (floaty.rs).
    pub(crate) fn line(&self) -> u32 {
        self.line
    }

    pub(crate) fn speaker(&self) -> u32 {
        self.speaker
    }

    pub(crate) fn voiced(&self) -> bool {
        self.voiced
    }
}

/// What the barks tell the audio and the performers: their voices, their gestures, written once their rules have run.
#[derive(Default)]
struct BarkOut {
    speak: Vec<Speak>,
    hush: Vec<Hush>,
    cancel: Vec<crate::audio::CancelFadeOut>,
    rows: Vec<paragon_core::animation::play::RowPlay>,
    started: Vec<u32>,
}

/// The bark manager's frame (`CAmbientDialogManager::Update` 0x006FF570, from the mode's base update, after the
/// dialogue's own): the clears the world asked for, then the entries run; and what it told the host, played. Its
/// seconds are the mode's (`GameMode::Update` 0x00694640 hands its own `dt` on at 0x00694640's call of the manager),
/// the frame clock's and not the world timer's: a line's 7 seconds do not stretch with the game's time scale.
/// Entries can advance into script conditions and actions, so run the core tick before drawing its events.
#[derive(SystemParam)]
pub(super) struct BarkFrame<'w> {
    _scripts: crate::scripting::rules::ScriptResources<'w>,
    _voices: Res<'w, Voices>,
    barks: Res<'w, Barks>,
    time: Res<'w, Time<crate::frame::Frame>>,
    clears: Option<Res<'w, BarkClears>>,
}

pub(super) fn bark_on(
    frame: Option<BarkFrame>,
    shown: Query<(Entity, &Bark)>,
    speaking: Query<&crate::audio::Speaking>,
    mut commands: Commands,
) {
    let Some(frame) = frame else { return };
    let clear = frame.clears.is_some_and(|clears| !clears.0.is_empty());
    let has_entries = !frame.barks.0.entries().is_empty();
    let has_events = frame.barks.0.has_events();
    if !has_entries && !clear && !has_events {
        return;
    }
    if has_entries || clear {
        // Keep the voice state from before any entry runs its line actions this frame.
        let done: Vec<_> = frame
            .barks
            .0
            .entries()
            .iter()
            .filter(|entry| entry.voiced())
            .filter_map(|entry| {
                let (entity, _) = shown.iter().find(|(_, bark)| bark.owner == entry.owner())?;
                let speaking = speaking.iter().any(|sp| sp.0 == VoiceSlot::Bark(entity));
                Some((entry.owner(), !speaking))
            })
            .collect();
        let dt = frame.time.delta_secs();
        commands.queue(move |world: &mut World| {
            let mut ambient = std::mem::take(&mut world.resource_mut::<Barks>().0);
            talk(world, |talk| {
                if clear {
                    ambient.clear_asked(talk);
                }
                ambient.update(talk, dt, &|owner| {
                    done.iter().find(|(o, _)| *o == owner).map(|(_, d)| *d)
                });
            });
            world.resource_mut::<Barks>().0 = ambient;
        });
    }
    commands.run_system_cached(draw_events);
}

#[derive(SystemParam)]
struct BarkMessages<'w> {
    speak: Option<MessageWriter<'w, Speak>>,
    hush: Option<MessageWriter<'w, Hush>>,
    cancel: Option<MessageWriter<'w, crate::audio::CancelFadeOut>>,
    rows: Option<MessageWriter<'w, paragon_core::animation::play::RowPlay>>,
}

fn draw_events(
    mut commands: Commands,
    mut access: ParamSet<(&World, (ResMut<Barks>, BarkMessages))>,
    talks: Res<Talks>,
    install: Res<crate::world::level::Install>,
    voices: Res<Voices>,
    shown: Query<(Entity, &Bark)>,
    mut tags: Local<Vec<(String, String)>>,
    drawings: crate::scripting::ObjectDrawings,
    reverbs: Query<&crate::audio::creature_sound::BodyReverb>,
) {
    let (mut barks, _) = access.p1();
    let events = barks.0.take_events();
    if tags.is_empty() {
        *tags = dialog_tags(&install.0);
    }
    let mut out = BarkOut::default();
    let reverb = |speaker| {
        let preset = drawings.entity(speaker).and_then(|e| reverbs.get(e).ok());
        preset.map_or_else(String::new, |preset| preset.0.clone())
    };
    play_events(
        &mut commands,
        seam::rules(access.p0()),
        &talks,
        events,
        &voices,
        &mut out,
        &shown,
        &tags,
        &reverb,
    );
    let (mut barks, mut messages) = access.p1();
    for owner in out.started {
        barks.0.voice_started(owner);
    }
    if !out.speak.is_empty()
        && let Some(writer) = &mut messages.speak
    {
        writer.write_batch(out.speak);
    }
    if !out.hush.is_empty()
        && let Some(writer) = &mut messages.hush
    {
        writer.write_batch(out.hush);
    }
    if !out.cancel.is_empty()
        && let Some(writer) = &mut messages.cancel
    {
        writer.write_batch(out.cancel);
    }
    if !out.rows.is_empty()
        && let Some(writer) = &mut messages.rows
    {
        writer.write_batch(out.rows);
    }
}

/// What the manager told the host, in order: a line played (its entity made where the entry has none, its voice asked
/// for, the manager told whether it started, its gesture played); a line over (its text gone, the speaker's revert); an
/// entry ended (its voice stopped, its face at rest at once with the end's flag, its entity gone).
fn play_events(
    commands: &mut Commands,
    world: &paragon_core::world::World,
    talks: &Talks,
    events: Vec<BarkEvent>,
    voices: &Voices,
    out: &mut BarkOut,
    shown: &Query<(Entity, &Bark)>,
    tags: &[(String, String)],
    reverb: &dyn Fn(u32) -> String,
) {
    let mut made: Vec<(u32, Entity)> = Vec::new();
    let mut gone: Vec<Entity> = Vec::new();
    for event in events {
        let entity_of = |owner: u32, made: &[(u32, Entity)]| {
            made.iter()
                .rev()
                .find(|(o, _)| *o == owner)
                .map(|(_, e)| *e)
                .or_else(|| {
                    shown
                        .iter()
                        .find(|(e, b)| b.owner == owner && !gone.contains(e))
                        .map(|(e, _)| e)
                })
        };
        match event {
            BarkEvent::Play(play) => {
                // The voice and the floating text are a creature's (`GetCreatureById` in `PlayLine` 0x006FE4A0); a
                // speaker of another kind plays the gesture alone.
                let text = if play.speaks {
                    paragon_core::conversation::text::plain_line(
                        tags,
                        world,
                        &talks.line_text(play.text, play.inline_text.as_deref()),
                    )
                } else {
                    String::new()
                };
                let voice = play
                    .speaks
                    .then(|| voice_of(voices, world, &play.voice_bank, play.text, play.no_vo_in_game))
                    .flatten();
                let bark = Bark {
                    owner: play.owner,
                    speaker: play.speaker,
                    #[cfg(feature = "gui")]
                    line: play.text,
                    #[cfg(feature = "gui")]
                    voiced: voice.is_some(),
                };
                let entity = if let Some(entity) = entity_of(play.owner, &made) {
                    commands.entity(entity).insert((bark, Text::new(text)));
                    entity
                } else {
                    let entity = commands.spawn((bark, bark_text(text))).id();
                    made.push((play.owner, entity));
                    entity
                };
                if let Some(clip) = voice {
                    out.speak.push(Speak {
                        slot: VoiceSlot::Bark(entity),
                        clip,
                        speaker: Some(play.speaker),
                        // The speaker's body emitter's preset, PlayVoice's last argument in `PlayLine` 0x006FE4A0
                        // (`&creature->soundEmitter.reverbPreset`), as `PlaySoundSetVoice` 0x0069FE50 passes it.
                        reverb: reverb(play.speaker),
                        keep_previous: Some(true), // the 1 pushed at 0x006FE6F6
                    });
                    out.started.push(play.owner);
                }
                if let Some(row) = play.animation {
                    out.rows.push(paragon_core::animation::play::RowPlay {
                        blend: paragon_core::game::performing::BLEND_CODE_FIFTH,
                        object: play.speaker,
                        row: row as i32,
                    });
                }
            }
            BarkEvent::LineOver { owner, revert } => {
                if let Some(entity) = entity_of(owner, &made) {
                    commands.entity(entity).insert(Text::new(""));
                }
                if let Some(speaker) = revert {
                    out.rows.push(paragon_core::animation::play::RowPlay {
                        blend: paragon_core::game::performing::BLEND_CODE_FIFTH,
                        object: speaker,
                        row: 1,
                    });
                }
            }
            BarkEvent::Ended { owner, cancel_fade } => {
                let Some(entity) = entity_of(owner, &made) else {
                    continue;
                };
                if cancel_fade {
                    out.cancel.push(crate::audio::CancelFadeOut(VoiceSlot::Bark(entity)));
                }
                out.hush.push(Hush(VoiceSlot::Bark(entity)));
                commands.entity(entity).despawn();
                made.retain(|(_, e)| *e != entity);
                gone.push(entity);
            }
        }
    }
}

/// Paragon's own text of a bark, shown where the floaty layer's movie is not played ([`bark_place`]).
fn bark_text(text: String) -> impl Bundle {
    (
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
    )
}

/// The barks under way as a save keeps them (`CAmbientDialogManager::WriteToSave` 0x006FE900, list 16530).
pub(crate) fn saved_barks(world: &bevy::ecs::world::World) -> Vec<paragon_formats::save::SavedBark> {
    let Some(barks) = world.get_resource::<Barks>() else {
        return Vec::new();
    };
    barks
        .0
        .write_to_save()
        .into_iter()
        .map(|b| paragon_formats::save::SavedBark {
            owner: b.owner,
            speaker: b.speaker,
            conversation: b.conversation,
            line: b.line_text,
        })
        .collect()
}

/// A save loaded: its barks queued to be made again by the manager's next running update (`ReadFromSave` 0x006FED90),
/// the barks under way let go with the world they ran in.
pub(super) fn restore_barks(
    mut commands: Commands,
    loaded: Option<Res<crate::save::savegame::LoadedGame>>,
    mut barks: ResMut<Barks>,
    shown: Query<Entity, With<Bark>>,
) {
    let Some(loaded) = loaded.filter(DetectChanges::is_changed) else {
        return;
    };
    let saved: Vec<BarkSave> = loaded
        .save
        .campaign
        .ambient_dialogs
        .iter()
        .map(|b| BarkSave {
            owner: b.owner,
            speaker: b.speaker,
            conversation: b.conversation.trim_end_matches(".dlg").to_owned(),
            line_text: b.line,
        })
        .collect();
    barks.0.read_from_save(&saved);
    barks.0.take_events();
    for entity in &shown {
        commands.entity(entity).despawn();
    }
}

/// The controlled creature whose place is used to check the bark's range.
pub(super) fn barks_near(party: Option<Res<PartyData>>) -> Option<u32> {
    party.map(|party| selection::controlled(&party))
}

/// Each bark over its speaker's head, shown while the controlled creature is within 35 m of the speaker: Paragon's
/// own text, where the floaty layer's movie is not played (else its ambient message is the line's, floaty.rs).
pub(super) fn bark_place(
    In(controlled): In<Option<u32>>,
    table: Option<Res<Objects>>,
    places: Query<&Place>,
    kinds: Query<&Object>,
    floaty: Option<Res<crate::ui::FloatyLayerPlayed>>,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::render::render_path::PathCamera>>,
    speakers: Query<&GlobalTransform>,
    objects: crate::scripting::ObjectDrawings,
    mut barks: Query<(&Bark, &mut Node, &mut Visibility, &ComputedNode)>,
) {
    let (Some(controlled), Some(table)) = (controlled, table) else {
        return;
    };
    let Some((camera, eye)) = cameras.iter().find(|(c, _)| c.is_active) else {
        return;
    };
    let hero = table.entity(controlled).and_then(|e| places.get(e).ok());
    for (bark, mut node, mut visibility, computed) in &mut barks {
        if floaty.is_some() {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        }
        let near = hero.is_some_and(|hero| {
            table
                .entity(bark.speaker)
                .filter(|&e| kinds.get(e).is_ok_and(|o| o.kind.is_object()))
                .and_then(|e| places.get(e).ok())
                .is_some_and(|speaker| {
                    let d = speaker.position - hero.position;
                    speaker.area == hero.area && (d.x * d.x + d.y * d.y + d.z * d.z).sqrt() <= BARK_RANGE
                })
        });
        // Over the head: the speaker's place two metres up, in Bevy's axes.
        let head = objects
            .entity(bark.speaker)
            .and_then(|e| speakers.get(e).ok())
            .map(|at| at.translation() + Vec3::Y * 2.1);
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

#[cfg(test)]
mod tests;
