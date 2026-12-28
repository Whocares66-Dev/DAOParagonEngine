//! Movie and sound actions, voices and subtitles.

use crate::conversation::cutscene::{CutsceneSound, Playing};
use crate::conversation::dialogue::open_conversation::Dialogue;
use crate::vector::ToGlam;
use bevy::ecs::system::{InMut, SystemParam};
use bevy::prelude::*;
use paragon_core::conversation::state::ConversationState;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object_table::Objects;

/// The audio and movies that a cutscene step can start or stop.
#[derive(SystemParam)]
pub(super) struct CutMedia<'w, 's> {
    commands: Commands<'w, 's>,
    install: Res<'w, crate::world::level::Install>,
    movies: ResMut<'w, crate::ui::video::Movies>,
    voices: Res<'w, crate::audio::Voices>,
    speak: MessageWriter<'w, crate::audio::Speak>,
    voice_queue: Option<Res<'w, crate::audio::VoiceQueue>>,
    sounds: MessageWriter<'w, CutsceneSound>,
    speaking: Query<'w, 's, &'static crate::audio::Speaking>,
    shown: Res<'w, crate::world::level::AreaToShow>,
    conversation: ResMut<'w, ConversationState>,
    table: Res<'w, Objects>,
    objects: Query<'w, 's, &'static Object>,
}

pub(super) fn play_media(
    (InMut(playing), In(female), In(movie_stopped)): (InMut<Playing>, In<bool>, In<bool>),
    mut f: CutMedia,
    mut dialogue: ResMut<Dialogue>,
) {
    if movie_stopped {
        f.movies.skip_cut();
    }
    // Its movies (APBM) go to the player, its spoken lines (ASLN) to the voices.
    for request in playing.movie_requests.drain(..) {
        info!(
            "cutscene {}: movie {} at {:.2} s",
            playing.name,
            request.name,
            playing.player.time()
        );
        f.movies.push(request);
    }
    for path in playing.engine_sounds.drain(..) {
        f.sounds.write(CutsceneSound::Engine { path });
    }
    f.sounds.write_batch(playing.sound_requests.drain(..));
    let mut line_starts = std::mem::take(&mut playing.line_starts);
    for start in line_starts.drain(..) {
        let mut voiced = false;
        let actor_entity = playing.actors.get(start.actor).and_then(|a| a.entity);
        if let Some((bank, text, speaker)) = start.voice
            && let Some(clip) = f.voices.voice(&bank, text, female)
        {
            // At the line's start, where the player has an area, the line's event takes the reverb preset of the
            // actor's place (`CCArea::GetReverbPresetAtPoint` CALL 0x007CF906, `SetReverbPresetName` CALL
            // 0x007CF913).
            let reverb = || {
                let at = playing
                    .actors
                    .get(start.actor)
                    .and_then(|a| a.position.glam())
                    .unwrap_or(Vec3::ZERO);
                f.shown.0.as_ref().map_or_else(String::new, |area| {
                    crate::audio::ambience::area_reverb_preset_at(area, Vec2::new(at.x, at.y)).to_owned()
                })
            };
            let slot = crate::audio::VoiceSlot::cutscene_actor(playing.is_line_cut(), start.actor);
            if playing.is_line_cut() {
                debug!(
                    "line cut {}: voice {} ({:.2} s) at {:.2} s",
                    playing.name,
                    clip.line,
                    clip.seconds,
                    playing.player.time()
                );
            } else {
                info!(
                    "cutscene {}: voice {} at {:.2} s",
                    playing.name,
                    clip.line,
                    playing.player.time()
                );
                playing.voice_heard = false;
            }
            playing.voiced = Some(text);
            voiced = true;
            // `ActionSpeakLine::Update` (0x007CF840) hands the voice to the actor's own face player
            // (`actor->GetFacialAnimationPlayer()`, `PlayAnimation(set, group, sound, faHeadMove, false)`), whether the
            // actor is mapped to a script object or is a figure of the cut's: the voice names the actor's drawing and
            // the line's level, and the face begins where every voice's does (`face::begin`).
            // `ActionSpeakLine::ActionSpeakLine` (0x007DC0D0) attaches `voiceEvent` to `actor->soundEmitter`
            // (`Actor::SetModelPlace` 0x007CF450, `Actor::SetOrientation` 0x007CDDE0).
            f.speak.write(crate::audio::Speak {
                slot,
                clip,
                speaker,
                reverb: reverb(),
                keep_previous: None,
                face_level: start.face_level,
                actor_entity,
                cut_emitter: Some(crate::audio::CutsceneLineEmitter {
                    position: playing.emitter_position(start.actor),
                    facing: playing.emitter_facing(start.actor),
                }),
            });
        }
        // With no voice event (`sound` 0: the event did not resolve or the bank is empty) the same call still loads
        // the set and plays the face, which then holds no voice.
        if let Some(entity) = actor_entity
            && let Some(text) = start.text.filter(|_| !voiced && !start.no_vo_in_game)
            && let Some(face) = female
                .then(|| crate::creature::face::named(&f.install.0, &format!("{text}_f")))
                .flatten()
                .or_else(|| crate::creature::face::named(&f.install.0, &format!("{text}_m")))
        {
            let level = start.face_level;
            f.commands.entity(entity).queue_silenced(move |mut e: EntityWorldMut| {
                crate::creature::face::play_animation(&mut e, face, level);
            });
        }
        // Even an action without a voice replaces the previous text. Dialogue keeps the text
        // until another SetNPCLine. Only a script cut clears its subtitle when the voice ends.
        if let Some(line) = playing.line {
            // A silent action has an actor too. Prefer its bound character's actual tag over
            // aliases such as PLAYER and HENCHMAN, then the mapping for an offscreen actor.
            let mapping = &playing.cut.actors[start.actor].mapping_tag;
            let tag = playing.actors[start.actor]
                .object
                .or_else(|| dialogue.owner().filter(|_| mapping.eq_ignore_ascii_case("OWNER")))
                .and_then(|id| f.table.entity(id))
                .and_then(|entity| f.objects.get(entity).ok())
                .map(|object| &object.tag)
                .filter(|tag| !tag.is_empty())
                .or_else(|| (!mapping.is_empty()).then_some(mapping))
                .cloned();
            dialogue
                .mode
                .set_cut_npc_line(line, start.text, start.inline_text, tag, voiced);
        } else {
            f.conversation
                .cutscene_mode
                .subtitle_mut()
                .set_inline(start.text, start.inline_text, voiced);
        }
    }
    playing.line_starts = line_starts;
    // `ActionSpeakLine`'s update (0x007CFA94): once all cut lines' voices are over (and none is parked waiting for
    // its face), the cutscene mode's text is cleared where it is still that line (`ClearSubtitle` 0x006920B0).
    let sounding = f.speaking.iter().any(|s| s.0.is_cutscene());
    let pending = f
        .voice_queue
        .as_deref()
        .is_some_and(crate::audio::VoiceQueue::has_parked_cutscene);
    if sounding {
        playing.voice_heard = true;
    } else if playing.voice_heard && !pending {
        playing.voice_heard = false;
        if playing.line.is_none() {
            f.conversation.cutscene_mode.subtitle_mut().clear(playing.voiced);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::gamesound::GameSoundPlugin;
    use crate::audio::mixer::{Mixer, Volumes, tests::loop_event};
    use crate::audio::{CutsceneVoiceActor, VoiceClip, VoiceSource, Voices};
    use crate::conversation::cutscene::Cutscenes;
    use crate::conversation::cutscene::tests_support::{acting, cut_of, play, timed};
    use crate::vector::ToCore;
    use paragon_core::audio::event::{MODE_3D, MODE_CUSTOM_ROLLOFF};
    use paragon_core::audio::voice;
    use paragon_formats::cutscene::{Kind, SpeakLine};
    use paragon_formats::plot::LocalisedString;
    use std::f32::consts::FRAC_PI_2;
    use std::sync::Arc;

    struct FixedVoice(Arc<crate::audio::soundbank::EventRef>);

    impl VoiceSource for FixedVoice {
        fn voice(&self, bank: &str, strref: u32, _female: bool) -> Option<VoiceClip> {
            Some(VoiceClip {
                line: format!("{bank}/{strref}_m"),
                event: Some(Arc::clone(&self.0)),
                seconds: 2.0,
                tone: None,
            })
        }
    }

    fn spatial_3d_voice_event(path: &str) -> Arc<crate::audio::soundbank::EventRef> {
        let mut event = loop_event(path);
        let e = &mut Arc::make_mut(&mut event.fev).events[0].event;
        e.mode = MODE_3D | MODE_CUSTOM_ROLLOFF;
        e.cone_inside = 30.0;
        e.cone_outside = 60.0;
        e.cone_outside_volume = 0.0;
        Arc::new(event)
    }

    fn silent_pcm16_fsb() -> Vec<u8> {
        use paragon_formats::fsb;
        // 10.24 seconds of silent 100 Hz mono PCM16 (1024 frames = 2048 bytes, a multiple of 32).
        const FRAMES: u32 = 1024;
        const DATA_BYTES: u32 = FRAMES * 2;
        let mut bank = b"FSB4".to_vec();
        for word in [
            1u32,
            fsb::SAMPLE_HEADER_SIZE as u32,
            DATA_BYTES,
            fsb::VERSION,
            fsb::bank_mode::MPEG_PADDED,
        ] {
            bank.extend(word.to_le_bytes());
        }
        bank.extend([0; 24]);
        let mut sample = [0u8; fsb::SAMPLE_HEADER_SIZE];
        sample[..2].copy_from_slice(&(fsb::SAMPLE_HEADER_SIZE as u16).to_le_bytes());
        sample[2..10].copy_from_slice(b"loop.wav");
        sample[32..36].copy_from_slice(&FRAMES.to_le_bytes());
        sample[36..40].copy_from_slice(&DATA_BYTES.to_le_bytes());
        sample[48..52].copy_from_slice(&(fsb::mode::BITS_16 | fsb::mode::MONO).to_le_bytes());
        sample[52..56].copy_from_slice(&100i32.to_le_bytes());
        sample[62..64].copy_from_slice(&1u16.to_le_bytes());
        bank.extend(sample);
        bank.resize(bank.len() + DATA_BYTES as usize, 0);
        bank
    }

    struct TempDirGuard(std::path::PathBuf);
    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// `ActionSpeakLine::ActionSpeakLine` (0x007DC0D0) attaches `voiceEvent` to `actor->soundEmitter`
    /// (`Actor::SetModelPlace` 0x007CF450, `Actor::SetOrientation` 0x007CDDE0), flushed every frame by
    /// `SoundEmitter::FlushTransformToInstances` (0x005B7710). An unmapped cutscene actor (`speaker: None`)
    /// must therefore start its 3-D line at its emitter position (not `(0, 0, 1.8)`), follow its emitter
    /// position and facing as the actor moves, and detach on `CutsceneSound::Release`.
    #[test]
    fn unmapped_cutscene_line_starts_at_actor_emitter_and_follows_actor_motion() {
        let game = std::env::temp_dir().join(format!("paragon-cut-vo-emitter-{}", std::process::id()));
        let _cleanup = TempDirGuard(game.clone());
        let override_dir = game.join("packages/core/override");
        std::fs::create_dir_all(&override_dir).unwrap();
        std::fs::write(override_dir.join("loop.fsb"), silent_pcm16_fsb()).unwrap();
        let install = Arc::new(paragon_assets::Index::build(&game, None, None).unwrap());
        let event = spatial_3d_voice_event("cut_bank/VO/42_m");

        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            TransformPlugin,
            bevy::state::app::StatesPlugin,
            crate::frame::FrameOrderPlugin,
        ));
        crate::scripting::rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.init_state::<paragon_core::gui::GameMode>()
            .init_resource::<Assets<AnimationClip>>()
            .init_resource::<Assets<bevy::animation::graph::AnimationGraph>>()
            .init_resource::<bevy::audio::GlobalVolume>()
            .insert_resource(crate::audio::audio_device::AudioOutput::headless())
            .init_resource::<crate::audio::audio_device::AppActive>()
            .insert_resource(crate::world::level::Install(install))
            .insert_resource(crate::world::level::AreaToShow(None))
            .init_resource::<crate::ui::video::Movies>()
            .init_resource::<Dialogue>()
            .init_resource::<Cutscenes>()
            .add_message::<CutsceneSound>()
            .insert_resource(Voices(Arc::new(FixedVoice(event))))
            .insert_resource(crate::settings::Settings {
                sound_off: false,
                voice: crate::settings::Voice::Off,
                ..default()
            })
            .add_plugins(GameSoundPlugin(game));

        let line_action = timed(
            Kind::SpeakLine(SpeakLine {
                text: Some(LocalisedString {
                    strref: 42,
                    text: String::new(),
                }),
                lipsync: String::new(),
                vo_bank: "cut_bank".into(),
                face_level: 0,
                no_vo_in_game: false,
            }),
            0.0,
            2.0,
        );
        let mut playing = play(cut_of(5.0, vec![acting(vec![line_action])]));
        let start_pos = Vec3::new(100.0, 200.0, 5.0);
        let start_turn = Quat::from_rotation_z(FRAC_PI_2);
        playing.actors[0].position = Some(start_pos.core());
        playing.actors[0].orientation = Some(start_turn.core());
        playing.start_actions(true, 0.0, 0.0);
        app.world_mut()
            .run_system_cached_with(play_media, (&mut playing, false, false))
            .unwrap();
        app.world_mut().resource_mut::<Cutscenes>().playing = Some(playing);

        let spatial_state = |app: &mut App| -> Vec<(Vec3, paragon_core::math::Vec3)> {
            let mut out = Vec::new();
            app.world_mut()
                .resource_mut::<Mixer>()
                .each_spatial(&Volumes::default(), |s, _, _| {
                    out.push((s.at, s.cone.direction));
                });
            out
        };

        // Frame 1: sound_voices starts the unmapped actor's line at the actor's emitter, not (0, 0, 1.8).
        app.update();
        let placed = spatial_state(&mut app);
        assert_eq!(placed.len(), 1);
        assert!(
            placed[0].0.abs_diff_eq(start_pos, 1e-4),
            "expected start at {start_pos}, got {}",
            placed[0].0
        );
        let expected_start_dir = voice::cone_direction((start_turn * Vec3::Y).core());
        assert!(
            (placed[0].1.glam() - expected_start_dir.glam()).length() < 1e-4,
            "expected initial facing {:?}, got {:?}",
            expected_start_dir,
            placed[0].1
        );

        // Frame 2: actor moves and turns -> cutscene_sounds flushes the new emitter position and facing.
        let moved_pos = Vec3::new(135.0, 225.0, 8.5);
        let moved_turn = Quat::IDENTITY;
        {
            let mut cutscenes = app.world_mut().resource_mut::<Cutscenes>();
            let playing = cutscenes.playing.as_mut().unwrap();
            playing.actors[0].position = Some(moved_pos.core());
            playing.actors[0].orientation = Some(moved_turn.core());
        }
        app.update();
        let moved = spatial_state(&mut app);
        assert_eq!(moved.len(), 1);
        assert!(
            moved[0].0.abs_diff_eq(moved_pos, 1e-4),
            "expected follow to {moved_pos}, got {}",
            moved[0].0
        );
        let expected_moved_dir = voice::cone_direction((moved_turn * Vec3::Y).core());
        assert!(
            (moved[0].1.glam() - expected_moved_dir.glam()).length() < 1e-4,
            "expected updated facing {:?}, got {:?}",
            expected_moved_dir,
            moved[0].1
        );

        // Frame 3: releasing the cut detaches the tailing voice before a new cutscene's actor can hijack it.
        let mut next = play(cut_of(5.0, vec![acting(vec![])]));
        next.actors[0].position = Some(Vec3::new(900.0, 900.0, 90.0).core());
        app.world_mut().resource_mut::<Cutscenes>().playing = Some(next);
        app.world_mut().write_message(CutsceneSound::Release { stop: false });
        app.update();
        let after_release = spatial_state(&mut app);
        assert_eq!(after_release.len(), 1);
        assert!(
            after_release[0].0.abs_diff_eq(moved_pos, 1e-4),
            "released tailing voice must stay at {moved_pos}, got {}",
            after_release[0].0
        );
        let detached: Vec<Option<usize>> = app
            .world_mut()
            .query::<&CutsceneVoiceActor>()
            .iter(app.world())
            .map(|c| c.0)
            .collect();
        assert_eq!(detached, [None]);
        let id = app
            .world_mut()
            .query::<&crate::audio::MixerVoice>()
            .single(app.world())
            .unwrap()
            .voices[0];
        assert!(
            app.world().resource::<Mixer>().is_managers(id),
            "~ActionSpeakLine (0x007D9760) pins the line"
        );
    }

    /// `ActionSpeakLine::Update` (`0x007CF840`, `DAODecomp/src/Conversation/Cutscene.cpp:1660-1772`): each actor owns
    /// its own voice slot (`VoiceSlot::Cutscene(actor)` / `VoiceSlot::LineCut(actor)`), so overlapping lines from
    /// different actors play simultaneously to completion without stopping each other, while skip (`0x007CE660`) and
    /// skipped release (`0x007D9760`) hush every speaking actor.
    #[test]
    fn overlapping_cutscene_lines_play_simultaneously_and_skip_and_release_hush_both() {
        use crate::audio::{Hush, MixerVoice, Speaking, VoiceSlot};
        use crate::conversation::cutscene::SKIP_MARKER;
        use crate::conversation::cutscene::tests_support::{blank_kind, play_line};
        use std::time::{Duration, Instant};

        let game = std::env::temp_dir().join(format!("paragon-cut-vo-overlap-{}", std::process::id()));
        let _cleanup = TempDirGuard(game.clone());
        let override_dir = game.join("packages/core/override");
        std::fs::create_dir_all(&override_dir).unwrap();
        std::fs::write(override_dir.join("loop.fsb"), silent_pcm16_fsb()).unwrap();
        let install = Arc::new(paragon_assets::Index::build(&game, None, None).unwrap());
        let event = spatial_3d_voice_event("cut_bank/VO/42_m");

        let mut clock = Instant::now();
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            TransformPlugin,
            bevy::state::app::StatesPlugin,
            crate::frame::FrameOrderPlugin,
        ));
        app.insert_resource(Time::new_with(crate::frame::Frame::made_at(clock)));
        crate::scripting::rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.init_state::<paragon_core::gui::GameMode>()
            .init_resource::<Assets<AnimationClip>>()
            .init_resource::<Assets<bevy::animation::graph::AnimationGraph>>()
            .init_resource::<bevy::audio::GlobalVolume>()
            .insert_resource(crate::audio::audio_device::AudioOutput::headless())
            .init_resource::<crate::audio::audio_device::AppActive>()
            .insert_resource(crate::world::level::Install(install))
            .insert_resource(crate::world::level::AreaToShow(None))
            .init_resource::<crate::ui::video::Movies>()
            .init_resource::<Dialogue>()
            .init_resource::<Cutscenes>()
            .add_message::<CutsceneSound>()
            .insert_resource(Voices(Arc::new(FixedVoice(event))))
            .insert_resource(crate::settings::Settings {
                sound_off: false,
                voice: crate::settings::Voice::Off,
                ..default()
            })
            .add_plugins(GameSoundPlugin(game));

        let tick = |app: &mut App, clock: &mut Instant, dt: Duration| {
            *clock += dt;
            app.world_mut()
                .resource_mut::<Time<crate::frame::Frame>>()
                .context_mut()
                .next = Some(*clock);
            app.update();
        };

        let speak_action = |strref: u32, start: f32, stop: f32| {
            timed(
                Kind::SpeakLine(SpeakLine {
                    text: Some(LocalisedString {
                        strref,
                        text: String::new(),
                    }),
                    lipsync: String::new(),
                    vo_bank: "cut_bank".into(),
                    face_level: 0,
                    no_vo_in_game: false,
                }),
                start,
                stop,
            )
        };

        let active_cut_voices = |app: &mut App| -> Vec<(VoiceSlot, bool, bool, bool)> {
            let entries: Vec<(VoiceSlot, Vec<crate::audio::mixer::VoiceId>)> = {
                let mut q = app.world_mut().query::<(&Speaking, &MixerVoice)>();
                q.iter(app.world()).map(|(s, m)| (s.0, m.voices.clone())).collect()
            };
            let mixer = app.world().resource::<Mixer>();
            entries
                .into_iter()
                .map(|(slot, ids)| {
                    let id = ids[0];
                    (slot, mixer.alive(id), mixer.is_sounding(id), mixer.is_stopping(id))
                })
                .collect()
        };

        let wait_until_sounding = |app: &mut App, clock: &mut Instant, expected_slot: VoiceSlot| {
            for _ in 0..50 {
                tick(app, clock, Duration::from_millis(50));
                if active_cut_voices(app)
                    .iter()
                    .any(|&(slot, alive, sounding, _)| slot == expected_slot && alive && sounding)
                {
                    return;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            panic!("{expected_slot:?} never finished loading into a live voice");
        };

        // 1. Two overlapping actors in a script cutscene both play simultaneously to natural completion.
        let mut playing = play(cut_of(
            8.0,
            vec![
                acting(vec![
                    speak_action(42, 0.0, 2.0),
                    timed(blank_kind(SKIP_MARKER), 4.0, 4.0),
                ]),
                acting(vec![speak_action(43, 0.5, 2.5)]),
            ],
        ));
        let pos_a = Vec3::new(10.0, 20.0, 1.0);
        let pos_b = Vec3::new(30.0, 40.0, 2.0);
        playing.actors[0].position = Some(pos_a.core());
        playing.actors[1].position = Some(pos_b.core());

        playing.start_actions(true, 0.0, 0.0);
        app.world_mut()
            .run_system_cached_with(play_media, (&mut playing, false, false))
            .unwrap();
        app.world_mut().resource_mut::<Cutscenes>().playing = Some(playing);
        wait_until_sounding(&mut app, &mut clock, VoiceSlot::Cutscene(0));

        // Advance Actor 0 by 5 s into its 10.24 s clip so it finishes before Actor 1.
        tick(&mut app, &mut clock, Duration::from_secs(5));
        tick(&mut app, &mut clock, Duration::from_millis(50));

        // Start Actor 1 while Actor 0 is still sounding -> BOTH play simultaneously without stopping each other!
        let mut playing = app.world_mut().resource_mut::<Cutscenes>().playing.take().unwrap();
        playing.start_actions(true, 0.4, 0.5);
        app.world_mut()
            .run_system_cached_with(play_media, (&mut playing, false, false))
            .unwrap();
        app.world_mut().resource_mut::<Cutscenes>().playing = Some(playing);
        wait_until_sounding(&mut app, &mut clock, VoiceSlot::Cutscene(1));

        let voices = active_cut_voices(&mut app);
        assert_eq!(
            voices.len(),
            2,
            "both overlapping actors must play simultaneously: {voices:?}"
        );
        assert!(voices.contains(&(VoiceSlot::Cutscene(0), true, true, false)));
        assert!(voices.contains(&(VoiceSlot::Cutscene(1), true, true, false)));

        // Run play_media while both are sounding so `voice_heard` is latched, then advance 6 s:
        // Actor 0 finishes naturally (>10.24 s), while Actor 1 (~6 s) keeps playing and subtitle stays up.
        let mut playing = app.world_mut().resource_mut::<Cutscenes>().playing.take().unwrap();
        app.world_mut()
            .run_system_cached_with(play_media, (&mut playing, false, false))
            .unwrap();
        app.world_mut().resource_mut::<Cutscenes>().playing = Some(playing);
        tick(&mut app, &mut clock, Duration::from_secs(6));
        tick(&mut app, &mut clock, Duration::from_millis(50));
        tick(&mut app, &mut clock, Duration::from_millis(50));
        let voices_after_a = active_cut_voices(&mut app);
        assert_eq!(
            voices_after_a,
            [(VoiceSlot::Cutscene(1), true, true, false)],
            "Actor 0 completes naturally while Actor 1 keeps playing"
        );
        let mut playing = app.world_mut().resource_mut::<Cutscenes>().playing.take().unwrap();
        app.world_mut()
            .run_system_cached_with(play_media, (&mut playing, false, false))
            .unwrap();
        app.world_mut().resource_mut::<Cutscenes>().playing = Some(playing);
        assert_eq!(
            app.world()
                .resource::<ConversationState>()
                .cutscene_mode
                .subtitle()
                .shown(2),
            Some(43),
            "subtitle must remain while Actor 1 is still speaking"
        );

        // Advance another 6 s: Actor 1 completes naturally too, and subtitle clears.
        tick(&mut app, &mut clock, Duration::from_secs(6));
        tick(&mut app, &mut clock, Duration::from_millis(50));
        tick(&mut app, &mut clock, Duration::from_millis(50));
        assert!(active_cut_voices(&mut app).is_empty());
        let mut playing = app.world_mut().resource_mut::<Cutscenes>().playing.take().unwrap();
        app.world_mut()
            .run_system_cached_with(play_media, (&mut playing, false, false))
            .unwrap();
        assert_eq!(
            app.world()
                .resource::<ConversationState>()
                .cutscene_mode
                .subtitle()
                .shown(2),
            None,
            "subtitle clears once all cutscene voices complete"
        );

        // 2. Skipping to a skip marker runs `stop_actions`, hushing BOTH overlapping script-cut actors.
        let mut playing = play(cut_of(
            8.0,
            vec![
                acting(vec![
                    speak_action(44, 0.0, 2.0),
                    timed(blank_kind(SKIP_MARKER), 4.0, 4.0),
                ]),
                acting(vec![speak_action(45, 0.5, 2.5)]),
            ],
        ));
        playing.start_actions(true, 0.0, 0.0);
        playing.start_actions(true, 0.4, 0.5);
        app.world_mut()
            .run_system_cached_with(play_media, (&mut playing, false, false))
            .unwrap();
        app.world_mut().resource_mut::<Cutscenes>().playing = Some(playing);
        wait_until_sounding(&mut app, &mut clock, VoiceSlot::Cutscene(0));
        wait_until_sounding(&mut app, &mut clock, VoiceSlot::Cutscene(1));
        assert_eq!(active_cut_voices(&mut app).len(), 2);

        let mut playing = app.world_mut().resource_mut::<Cutscenes>().playing.take().unwrap();
        let mut rules_world = paragon_core::world::World::default();
        rules_world.ecs_mut().init_resource::<Messages<Hush>>();
        assert!(playing.player.seek_to_next_skip_marker(&mut rules_world));
        let mut jumped = false;
        for _ in 0..3 {
            if matches!(
                playing.update(0.1, &mut rules_world),
                paragon_core::conversation::cutscene::cutscene_player::PlayerUpdate::Step { step, .. } if step.jumped
            ) {
                jumped = true;
            }
        }
        assert!(jumped, "skip marker seek must jump");
        let skip_hushes: Vec<VoiceSlot> = rules_world
            .ecs_mut()
            .resource_mut::<Messages<Hush>>()
            .drain()
            .map(|Hush(slot)| slot)
            .collect();
        assert_eq!(skip_hushes, [VoiceSlot::Cutscene(0), VoiceSlot::Cutscene(1)]);

        for slot in skip_hushes {
            app.world_mut().write_message(Hush(slot));
        }
        tick(&mut app, &mut clock, Duration::from_millis(50));
        assert!(
            active_cut_voices(&mut app).is_empty(),
            "skipping must hush both overlapping cutscene voices"
        );

        // 3. Two overlapping actors in a dialogue line cut play concurrently under `VoiceSlot::LineCut(actor)`, and
        //    skipped release (`~ActionSpeakLine` 0x007D9760) hushes both.
        let mut line_playing = play_line(cut_of(
            5.0,
            vec![
                acting(vec![speak_action(50, 0.0, 2.0)]),
                acting(vec![speak_action(51, 0.5, 2.5)]),
            ],
        ));
        line_playing.start_actions(true, 0.0, 0.0);
        app.world_mut()
            .run_system_cached_with(play_media, (&mut line_playing, false, false))
            .unwrap();
        app.world_mut().resource_mut::<Cutscenes>().playing = Some(line_playing);
        wait_until_sounding(&mut app, &mut clock, VoiceSlot::LineCut(0));

        let mut line_playing = app.world_mut().resource_mut::<Cutscenes>().playing.take().unwrap();
        line_playing.start_actions(true, 0.4, 0.5);
        app.world_mut()
            .run_system_cached_with(play_media, (&mut line_playing, false, false))
            .unwrap();
        app.world_mut().resource_mut::<Cutscenes>().playing = Some(line_playing);
        wait_until_sounding(&mut app, &mut clock, VoiceSlot::LineCut(1));

        let line_voices = active_cut_voices(&mut app);
        assert_eq!(
            line_voices.len(),
            2,
            "both overlapping line-cut actors must play simultaneously: {line_voices:?}"
        );
        assert!(line_voices.contains(&(VoiceSlot::LineCut(0), true, true, false)));
        assert!(line_voices.contains(&(VoiceSlot::LineCut(1), true, true, false)));

        let mut line_playing = app.world_mut().resource_mut::<Cutscenes>().playing.take().unwrap();
        line_playing.player.skip_to_end();
        let mut queue = bevy::ecs::world::CommandQueue::default();
        let mut release_rules = paragon_core::world::World::default();
        crate::conversation::cutscene::binding::release(&mut queue, line_playing, &mut release_rules, None, None);
        queue.apply(app.world_mut());
        tick(&mut app, &mut clock, Duration::from_millis(50));
        assert!(
            active_cut_voices(&mut app).is_empty(),
            "skipped release must hush both overlapping line-cut voices"
        );
    }

    fn minimal_fxe(name: &str) -> Vec<u8> {
        let mut buf = b"BIOE".to_vec();
        let push_u16 = |b: &mut Vec<u8>, v: u16| b.extend_from_slice(&v.to_le_bytes());
        let push_u32 = |b: &mut Vec<u8>, v: u32| b.extend_from_slice(&v.to_le_bytes());
        let push_f32 = |b: &mut Vec<u8>, v: f32| b.extend_from_slice(&v.to_le_bytes());
        let push_str = |b: &mut Vec<u8>, s: &str| {
            push_u32(b, s.len() as u32);
            b.extend_from_slice(s.as_bytes());
        };
        // Header (FaceFX SDK 1.7 archive version 1710).
        push_u32(&mut buf, 1710);
        push_str(&mut buf, "Bioware Edmonton");
        push_str(&mut buf, "Dragon Age");
        push_u32(&mut buf, 1);
        push_u16(&mut buf, 1);
        push_u32(&mut buf, 1); // 1 bucket
        push_u32(&mut buf, 0); // bucket hash
        let versions = [
            ("FxAnimSet", 0u16),
            ("FxAnim", 6),
            ("FxAnimCurve", 1),
            ("FxAnimGroup", 0),
            ("FxName", 1),
        ];
        push_u32(&mut buf, versions.len() as u32);
        for (class, ver) in versions {
            push_str(&mut buf, class);
            push_u16(&mut buf, ver);
        }
        let names = [name, "Default", "open"];
        push_u32(&mut buf, names.len() as u32);
        for n in names {
            push_str(&mut buf, n);
        }
        push_u32(&mut buf, 0); // set name = name
        push_u32(&mut buf, 0); // second_slot
        push_u32(&mut buf, 1); // 1 group
        push_u32(&mut buf, 1); // group name = "Default"
        push_u32(&mut buf, 1); // 1 anim
        push_u32(&mut buf, 0); // anim name = name
        push_u32(&mut buf, 1); // 1 curve
        push_u32(&mut buf, 2); // curve node = "open"
        push_u32(&mut buf, paragon_formats::face_fx::Interpolation::Linear as u32);
        push_u32(&mut buf, 2); // 2 keys
        for (t, v) in [(-0.2f32, 0.0f32), (1.0, 1.0)] {
            push_f32(&mut buf, t);
            push_f32(&mut buf, v);
            push_f32(&mut buf, 0.0);
            push_f32(&mut buf, 0.0);
        }
        push_u32(&mut buf, 1); // counts len
        push_u32(&mut buf, 2); // curve 0 has 2 keys
        push_f32(&mut buf, 0.1); // blendIn
        push_f32(&mut buf, 0.2); // blendOut
        push_u32(&mut buf, 0); // boneWeights
        push_str(&mut buf, "");
        push_str(&mut buf, "");
        push_u32(&mut buf, 0xFFFF_FFFF);
        buf
    }

    /// A delayed/waiting cutscene voice started after `CutsceneSound::Release` must spawn with
    /// `CutsceneVoiceActor(None)` at its snapshotted initial emitter position and never follow a
    /// subsequent cutscene's actor of the same index, while a fresh voice from the new cutscene
    /// still attaches normally.
    #[test]
    fn delayed_cutscene_voice_started_after_release_stays_detached_from_next_cutscene() {
        use crate::audio::{StartVoice, VoiceQueue, VoiceSlot};

        let game = std::env::temp_dir().join(format!("paragon-cut-vo-delayed-release-{}", std::process::id()));
        let _cleanup = TempDirGuard(game.clone());
        let override_dir = game.join("packages/core/override");
        std::fs::create_dir_all(&override_dir).unwrap();
        std::fs::write(override_dir.join("loop.fsb"), silent_pcm16_fsb()).unwrap();
        std::fs::write(override_dir.join("42_m.fxe"), minimal_fxe("42_m")).unwrap();
        let install = Arc::new(paragon_assets::Index::build(&game, None, None).unwrap());
        let event = spatial_3d_voice_event("cut_bank/VO/42_m");

        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            TransformPlugin,
            bevy::state::app::StatesPlugin,
            crate::frame::FrameOrderPlugin,
        ));
        crate::scripting::rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.init_state::<paragon_core::gui::GameMode>()
            .init_resource::<Assets<AnimationClip>>()
            .init_resource::<Assets<bevy::animation::graph::AnimationGraph>>()
            .init_resource::<bevy::audio::GlobalVolume>()
            .insert_resource(crate::audio::audio_device::AudioOutput::headless())
            .init_resource::<crate::audio::audio_device::AppActive>()
            .insert_resource(crate::world::level::Install(Arc::clone(&install)))
            .insert_resource(crate::world::level::AreaToShow(None))
            .init_resource::<crate::ui::video::Movies>()
            .init_resource::<Dialogue>()
            .init_resource::<Cutscenes>()
            .add_message::<CutsceneSound>()
            .insert_resource(Voices(Arc::new(FixedVoice(event))))
            .insert_resource(crate::settings::Settings {
                sound_off: false,
                voice: crate::settings::Voice::Off,
                ..default()
            })
            .add_plugins(GameSoundPlugin(game));

        let speak_action = |strref: u32| {
            timed(
                Kind::SpeakLine(SpeakLine {
                    text: Some(LocalisedString {
                        strref,
                        text: String::new(),
                    }),
                    lipsync: String::new(),
                    vo_bank: "cut_bank".into(),
                    face_level: 0,
                    no_vo_in_game: false,
                }),
                0.0,
                2.0,
            )
        };

        let spatial_positions = |app: &mut App| -> Vec<Vec3> {
            let mut out = Vec::new();
            app.world_mut()
                .resource_mut::<Mixer>()
                .each_spatial(&Volumes::default(), |s, _, _| out.push(s.at));
            out
        };

        let cut_actors = |app: &mut App| -> Vec<Option<usize>> {
            app.world_mut()
                .query::<&CutsceneVoiceActor>()
                .iter(app.world())
                .map(|c| c.0)
                .collect()
        };

        // Frame 1: Cutscene 1 queues a voice on actor 0 that parks waiting on its FacePlay.
        let face_play = crate::creature::face::named(&install, "42_m")
            .flatten()
            .expect("synthetic fxe face play");
        let actor_entity = app.world_mut().spawn(face_play).id();

        let cut1_pos = Vec3::new(100.0, 200.0, 5.0);
        let mut cut1 = play(cut_of(5.0, vec![acting(vec![speak_action(42)])]));
        cut1.actors[0].entity = Some(actor_entity);
        cut1.actors[0].position = Some(cut1_pos.core());
        cut1.start_actions(true, 0.0, 0.0);
        app.world_mut()
            .run_system_cached_with(play_media, (&mut cut1, false, false))
            .unwrap();
        app.world_mut().resource_mut::<Cutscenes>().playing = Some(cut1);
        app.update();

        assert!(
            app.world().resource::<VoiceQueue>().has_parked_cutscene(),
            "actor 0's voice must be parked waiting for its face"
        );
        assert!(spatial_positions(&mut app).is_empty(), "not started yet");

        // Frame 2: Cutscene 1 releases and Cutscene 2 begins with actor 0 at a completely different position.
        let cut2_pos = Vec3::new(900.0, 900.0, 90.0);
        let mut cut2 = play(cut_of(5.0, vec![acting(vec![])]));
        cut2.actors[0].position = Some(cut2_pos.core());
        app.world_mut().resource_mut::<Cutscenes>().playing = Some(cut2);
        app.world_mut().write_message(CutsceneSound::Release { stop: false });
        app.update();

        // Frame 3: The delayed StartVoice for Cutscene 1's parked voice arrives after Release.
        app.world_mut().write_message(StartVoice {
            slot: VoiceSlot::Cutscene(0),
        });
        app.update();

        let started = spatial_positions(&mut app);
        assert_eq!(started.len(), 1);
        assert!(
            started[0].abs_diff_eq(cut1_pos, 1e-4),
            "delayed voice must start at Cutscene 1's snapshotted position {cut1_pos}, got {}",
            started[0]
        );
        assert_eq!(
            cut_actors(&mut app),
            [None],
            "delayed voice started after Release must get CutsceneVoiceActor(None)"
        );
        let id = app
            .world_mut()
            .query::<&crate::audio::MixerVoice>()
            .single(app.world())
            .unwrap()
            .voices[0];
        assert!(app.world().resource::<Mixer>().is_managers(id));

        // Frame 4: Cutscene 2 moves its actor 0 -> the detached tailing voice must not move.
        let cut2_moved = Vec3::new(1200.0, 1200.0, 120.0);
        app.world_mut()
            .resource_mut::<Cutscenes>()
            .playing
            .as_mut()
            .unwrap()
            .actors[0]
            .position = Some(cut2_moved.core());
        app.update();
        let after_move = spatial_positions(&mut app);
        assert_eq!(after_move.len(), 1);
        assert!(
            after_move[0].abs_diff_eq(cut1_pos, 1e-4),
            "detached voice must stay stationary at {cut1_pos}, got {}",
            after_move[0]
        );
        assert_eq!(cut_actors(&mut app), [None]);

        // Frame 5: A queued Speak that starts immediately after Release cleared `Cutscenes.playing = None`
        // also spawns with `CutsceneVoiceActor(None)` and does not attach when a third cutscene starts.
        let orphan_pos = Vec3::new(50.0, 60.0, 7.0);
        let mut cut_orphan = play(cut_of(5.0, vec![acting(vec![]), acting(vec![speak_action(43)])]));
        cut_orphan.actors[1].position = Some(orphan_pos.core());
        cut_orphan.start_actions(true, 0.0, 0.0);
        app.world_mut()
            .run_system_cached_with(play_media, (&mut cut_orphan, false, false))
            .unwrap();
        app.world_mut().resource_mut::<Cutscenes>().playing = None;
        app.world_mut().write_message(CutsceneSound::Release { stop: false });
        app.update();

        let cut3_pos_0 = Vec3::new(300.0, 400.0, 10.0);
        let cut3_pos_1 = Vec3::new(500.0, 600.0, 20.0);
        let mut cut3 = play(cut_of(5.0, vec![acting(vec![speak_action(44)]), acting(vec![])]));
        cut3.actors[0].position = Some(cut3_pos_0.core());
        cut3.actors[1].position = Some(cut3_pos_1.core());
        // Fresh voice from Cutscene 3 on actor 0 still attaches and follows actor 0, while actor 1's
        // post-release voice stays detached at `orphan_pos`.
        cut3.start_actions(true, 0.0, 0.0);
        app.world_mut()
            .run_system_cached_with(play_media, (&mut cut3, false, false))
            .unwrap();
        app.world_mut().resource_mut::<Cutscenes>().playing = Some(cut3);
        app.update();

        let cut3_moved_0 = Vec3::new(350.0, 450.0, 15.0);
        {
            let mut cutscenes = app.world_mut().resource_mut::<Cutscenes>();
            let playing = cutscenes.playing.as_mut().unwrap();
            playing.actors[0].position = Some(cut3_moved_0.core());
            playing.actors[1].position = Some(Vec3::new(777.0, 888.0, 99.0).core());
        }
        app.update();

        let positions = spatial_positions(&mut app);
        assert!(
            positions.iter().any(|p| p.abs_diff_eq(orphan_pos, 1e-4)),
            "post-release voice must remain stationary at {orphan_pos}, got {positions:?}"
        );
        assert!(
            positions.iter().any(|p| p.abs_diff_eq(cut3_moved_0, 1e-4)),
            "fresh Cutscene 3 actor 0 voice must follow to {cut3_moved_0}, got {positions:?}"
        );
        let mut actors = cut_actors(&mut app);
        actors.sort();
        assert_eq!(actors, [None, Some(0)]);
    }
}
