//! Barks as the app plays them: core's bark manager (`paragon_core::conversation::ambient::AmbientDialogs`) run each
//! frame, and what it tells the host played: each line's voice, its text over the speaker, its gesture; each entry's
//! end.

use crate::audio::{Hush, Speak, VoiceSlot, Voices};
use crate::conversation::dialogue::rules_host::{talk, talk_parts};
use crate::conversation::dialogue::talks::{Talks, dialog_tags, voice_of};
use crate::scripting::rules as seam;
use bevy::ecs::system::InMut;
use bevy::prelude::*;
use paragon_core::conversation::ambient::{AmbientDialogs, BARK_RANGE, BarkEvent, BarkSave};
use paragon_core::game::party::{PartyData, selection};
use paragon_core::world::resources::BarkClears;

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
pub(crate) struct BarkOut {
    speak: Vec<Speak>,
    hush: Vec<Hush>,
    cancel: Vec<crate::audio::CancelFadeOut>,
    rows: Vec<crate::scripting::performer::play_rows::PlayRow>,
}

impl BarkOut {
    fn write(self, world: &mut World) {
        for m in self.speak {
            world.write_message(m);
        }
        for m in self.hush {
            world.write_message(m);
        }
        for m in self.cancel {
            world.write_message(m);
        }
        for m in self.rows {
            world.write_message(m);
        }
    }
}

/// The bark manager's frame (`CAmbientDialogManager::Update` 0x006FF570, from the mode's base update, after the
/// dialogue's own): the clears the world asked for, then the entries run; and what it told the host, played. Its
/// seconds are the mode's (`GameMode::Update` 0x00694640 hands its own `dt` on at 0x00694640's call of the manager),
/// the frame clock's and not the world timer's: a line's 7 seconds do not stretch with the game's time scale.
/// Exclusive: the entries run the conversation's rules over the whole world.
pub(super) fn bark_on(
    world: &mut World,
    shown: &mut QueryState<(Entity, &Bark)>,
    speaking: &mut QueryState<&crate::audio::Speaking>,
    mut done: Local<Vec<(u32, bool)>>,
) {
    if !talk_parts(world) || !world.contains_resource::<Voices>() {
        return;
    }
    let Some(dt) = world.get_resource::<Time<crate::frame::Frame>>().map(Time::delta_secs) else {
        return;
    };
    world.try_resource_scope(|world, mut barks: Mut<Barks>| {
        // Keep the voice state from before any entry runs its line actions this frame.
        done.clear();
        done.extend(barks.0.entries().iter().filter_map(|entry| {
            if !entry.voiced() {
                return None;
            }
            let (entity, _) = shown.iter(world).find(|(_, bark)| bark.owner == entry.owner())?;
            let speaking = speaking.iter(world).any(|sp| sp.0 == VoiceSlot::Bark(entity));
            Some((entry.owner(), !speaking))
        }));
        let clear = world
            .get_resource::<BarkClears>()
            .is_some_and(|clears| !clears.0.is_empty());
        talk(world, |talk| {
            if clear {
                barks.0.clear_asked(talk);
            }
            barks.0.update(talk, dt, &|owner| {
                done.iter().find(|(o, _)| *o == owner).map(|(_, d)| *d)
            });
        });
        let mut queue = bevy::ecs::world::CommandQueue::default();
        if let Ok(out) = world.run_system_cached_with(draw_events, (&mut barks.0, &mut queue)) {
            out.write(world);
        }
        queue.apply(world);
    });
}

fn draw_events(
    (InMut(ambient), InMut(queue)): (InMut<AmbientDialogs>, InMut<bevy::ecs::world::CommandQueue>),
    commands: Commands,
    world: &World,
    talks: Res<Talks>,
    install: Res<crate::world::level::Install>,
    voices: Res<Voices>,
    shown: Query<(Entity, &Bark)>,
    mut tags: Local<Vec<(String, String)>>,
) -> BarkOut {
    if tags.is_empty() {
        *tags = dialog_tags(&install.0);
    }
    let mut out = BarkOut::default();
    play_events(
        &mut commands.rebound_to(queue),
        seam::rules(world),
        &talks,
        ambient,
        &voices,
        &mut out,
        &shown,
        &tags,
    );
    out
}

/// What the manager told the host, in order: a line played (its entity made where the entry has none, its voice asked
/// for, the manager told whether it started, its gesture played); a line over (its text gone, the speaker's revert); an
/// entry ended (its voice stopped, its face at rest at once with the end's flag, its entity gone).
pub(super) fn play_events(
    commands: &mut Commands,
    world: &paragon_core::world::World,
    talks: &Talks,
    ambient: &mut AmbientDialogs,
    voices: &Voices,
    out: &mut BarkOut,
    shown: &Query<(Entity, &Bark)>,
    tags: &[(String, String)],
) {
    let mut made: Vec<(u32, Entity)> = Vec::new();
    let mut gone: Vec<Entity> = Vec::new();
    for event in ambient.take_events() {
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
                    paragon_core::conversation::text::plain_line(tags, world, &talks.text(play.text))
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
                        reverb: String::new(),
                        keep_previous: Some(true), // the 1 pushed at 0x006FE6F6
                    });
                    ambient.voice_started(play.owner);
                }
                if let Some(row) = play.animation {
                    out.rows.push(crate::scripting::performer::play_rows::PlayRow {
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
                    out.rows.push(crate::scripting::performer::play_rows::PlayRow {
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
pub(crate) fn saved_barks(world: &bevy::ecs::world::World) -> Vec<paragon_assets::save::SavedBark> {
    let Some(barks) = world.get_resource::<Barks>() else {
        return Vec::new();
    };
    barks
        .0
        .write_to_save()
        .into_iter()
        .map(|b| paragon_assets::save::SavedBark {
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
    world: Option<seam::Rules>,
    floaty: Option<Res<crate::ui::FloatyLayerPlayed>>,
    cameras: Query<(&Camera, &GlobalTransform), With<crate::render::render_path::PathCamera>>,
    speakers: Query<&GlobalTransform>,
    objects: crate::scripting::ObjectDrawings,
    mut barks: Query<(&Bark, &mut Node, &mut Visibility, &ComputedNode)>,
) {
    let (Some(controlled), Some(world)) = (controlled, world) else {
        return;
    };
    let Some((camera, eye)) = cameras.iter().find(|(c, _)| c.is_active) else {
        return;
    };
    let hero = world.place(controlled);
    for (bark, mut node, mut visibility, computed) in &mut barks {
        if floaty.is_some() {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        }
        let near = hero.is_some_and(|hero| {
            world
                .object(bark.speaker)
                .and(world.place(bark.speaker))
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
