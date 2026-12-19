use super::{settle, skip, update};
use crate::conversation::cutscene::playing::step_times;
use crate::conversation::cutscene::tests_support::{
    ACTION_START, ACTION_STOP, CUT_RUN_TIME, POSE_LENGTH, POSE_START, STEP_END, acting, blank_actor, blank_kind,
    cut_of, play, timed,
};
use crate::conversation::cutscene::{Clip, SKIP_MARKER};
use crate::conversation::cutscene::{CutsceneSound, Cutscenes};
use crate::conversation::dialogue::open_conversation::Dialogue;
use crate::scripting::{ScriptCache, rules as seam};
use bevy::prelude::*;
use paragon_core::animation::clip_set::Sampling;
use paragon_core::conversation::cutscene::actions::ActionKind;
use paragon_core::conversation::cutscene::cutscene_player::PlayerUpdate;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::gui::{GameMode, Interface};
use paragon_core::world::state::object::ObjectType;
use paragon_formats::cutscene::Kind;
use paragon_formats::cutscene::{Actor, Cutscene};

fn empty_install() -> std::sync::Arc<paragon_assets::Index> {
    let empty = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/empty-install");
    std::sync::Arc::new(paragon_assets::Index::build(&empty, None, None).unwrap())
}

#[test]
fn cutscene_animatic_requests_movie_once_and_finishes_the_cut() {
    let install = empty_install();
    for disabled in [false, true] {
        let mut app = App::new();
        seam::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.insert_resource(crate::world::level::Install(install.clone()))
            .insert_resource(crate::world::level::AreaToShow(None))
            .insert_resource(crate::audio::Voices(std::sync::Arc::new(crate::audio::Silent)))
            .init_resource::<ScriptCache>()
            .init_resource::<Time<crate::frame::Frame>>()
            .init_resource::<crate::ui::video::Movies>()
            .init_resource::<Dialogue>()
            .init_resource::<Cutscenes>()
            .add_systems(Update, update);
        let world = app.world_mut();
        world.resource_mut::<Interface>().movie.disabled = disabled;
        world
            .resource_mut::<GameModeController>()
            .set_mode_for_test(GameMode::Cutscene);
        let mut cut = cut_of(CUT_RUN_TIME, Vec::new());
        cut.movie = "animatic".to_owned();
        world.resource_mut::<Cutscenes>().playing = Some(play(cut));

        app.update();
        let world = app.world();
        let interface = world.resource::<Interface>();
        assert_eq!(interface.movie.active, !disabled);
        assert_eq!(interface.movies.len(), usize::from(!disabled));
        if !disabled {
            assert_eq!(interface.movies, ["animatic.bik"]);
            assert_eq!(
                world.resource::<GameModeController>().requests()[0].mode,
                GameMode::Movie
            );
        }
        // The player's update is core's (`CutscenePlayer::update`), which asks through the one `PlayMovie` port
        // (0x006DC680): its ducking cue is played with the request (0x006DC6FD), and not at all with movies off.
        let cue = paragon_core::gui::sound::SoundRequest::Engine(paragon_core::audio::ducking::ON_MOVIE);
        let cues = seam::rules(world)
            .told_iter::<paragon_core::gui::sound::SoundRequest>()
            .filter(|told| **told == cue)
            .count();
        assert_eq!(cues, usize::from(!disabled));
        let cuts = world.resource::<Cutscenes>();
        let playing = cuts.playing.as_ref().unwrap();
        assert!(playing.player.is_over());
        assert_eq!(playing.stepped, f32::NEG_INFINITY);
        assert!(cuts.finished.is_none());

        app.update();
        let world = app.world();
        let cuts = world.resource::<Cutscenes>();
        assert!(cuts.playing.is_none());
        assert!(cuts.finished.is_some());
        assert_eq!(
            world.resource::<GameModeController>().requests().len(),
            usize::from(!disabled)
        );
    }
}

#[test]
fn cutscene_fog_override_uses_frame_space_once() {
    use crate::conversation::cutscene::picture::set_fog_override;
    use crate::render::frame_space::srgb_to_linear_rgb;
    use crate::render::render_path::{FogRecord, SetFogOverride};
    use paragon_formats::cutscene::Fog;

    let authored = Vec3::new(-0.0, 0.5, 2.0);
    let action = timed(
        Kind::SetFog(Fog {
            enabled: true,
            color: authored.to_array(),
            intensity: 0.5,
            cap: 0.75,
            zenith: 30.0,
        }),
        0.0,
        10.0,
    );
    let mut playing = play(cut_of(10.0, vec![acting(vec![action])]));
    let mut rules = paragon_core::world::World::default();
    assert!(matches!(playing.update(0.5, &mut rules), PlayerUpdate::Step { .. }));
    let expected = srgb_to_linear_rgb(authored);

    let mut app = App::new();
    app.add_message::<SetFogOverride>()
        .init_resource::<Cutscenes>()
        .add_systems(Update, set_fog_override);
    app.world_mut().resource_mut::<Cutscenes>().playing = Some(playing);
    let sent = |app: &mut App| {
        app.world_mut()
            .resource_mut::<Messages<SetFogOverride>>()
            .drain()
            .collect::<Vec<_>>()
    };
    app.update();
    let [
        SetFogOverride(Some(FogRecord {
            colour,
            intensity,
            cap,
            zenith,
        })),
    ] = sent(&mut app)[..]
    else {
        panic!("expected one cutscene fog override");
    };
    assert_eq!(
        colour.to_array().map(f32::to_bits),
        expected.to_array().map(f32::to_bits)
    );
    assert_eq!((intensity, cap, zenith), (0.5, 0.75, 30.0));

    let mut cuts = app.world_mut().resource_mut::<Cutscenes>();
    cuts.playing.as_mut().unwrap().update(0.5, &mut rules);
    app.update();
    assert!(sent(&mut app).is_empty());
    app.world_mut().resource_mut::<Cutscenes>().playing = None;
    app.update();
    assert_eq!(sent(&mut app), [SetFogOverride(None)]);
}

/// `Actor::UpdateFollowerAniHack` (0x007D6140, from `UpdateBetweenCategories` 0x007D8610 at 0x007D863B): the
/// transition clip's length is 0 until the actor's first update, so its end is no step time before it and start +
/// length after. The transition is the bind's (`UpdatePoseTransition` 0x007CE490): another pose before names it.
#[test]
fn update_follower_ani_hack_0x007d6140_sets_the_pose_length_the_step_times_use() {
    let actor = Actor {
        pose: Some(1),
        previous_pose: Some(2),
        transition_delay: POSE_START,
        pose_speed: 1.0,
        // A kind `CreateAction` (0x007DDAA0) makes, so the list keeps it.
        actions: vec![timed(
            blank_kind(ActionKind::CameraFov as u8),
            ACTION_START,
            ACTION_STOP,
        )],
        ..blank_actor()
    };
    let mut playing = play(cut_of(CUT_RUN_TIME, vec![actor]));
    playing.actors[0].state.pose.update_pose_transition(None);
    playing.actors[0].on_graph = true;
    playing.actors[0].transition = Some(Clip {
        node: AnimationNodeIndex::default(),
        length: POSE_LENGTH,
        sampling: Sampling::Normal,
    });
    let before = step_times(&playing.cut, &playing.actors, f32::NEG_INFINITY, STEP_END);
    assert_eq!(before, [ACTION_START, ACTION_STOP, STEP_END]);
    playing.run_to(ACTION_STOP);
    let after = step_times(&playing.cut, &playing.actors, f32::NEG_INFINITY, STEP_END);
    assert_eq!(after, [ACTION_START, ACTION_STOP, POSE_START + POSE_LENGTH, STEP_END]);
}

/// A skip to a marker cuts short what plays (StopActions over every actor, 0x007E3D30): the voice (its face with
/// it) and the sounds, the clock jumped; past the last marker the cut ends instead.
#[test]
fn a_skip_to_a_marker_stops_the_voice_and_sounds() {
    /// Fixture: the skip marker's start.
    const SEEK_MARKER: f32 = 5.0;
    /// Fixture: the cut's run time.
    const SEEK_RUN_TIME: f32 = 10.0;
    /// Fixture: the seconds of one update.
    const SEEK_FRAME: f32 = 0.1;
    use crate::audio::{Hush, VoiceSlot};
    let mut app = App::new();
    paragon_core::world::World::install(app.world_mut());
    app.add_message::<crate::input::KeyMessage>()
        .add_message::<CutsceneSound>()
        .add_message::<crate::audio::music::MusicCommand>()
        .add_message::<Hush>()
        .init_resource::<crate::conversation::dialogue::DialogueInput>()
        .init_resource::<crate::ui::video::Movies>()
        .init_resource::<Cutscenes>()
        .add_systems(Update, skip);
    let marker = timed(blank_kind(SKIP_MARKER), SEEK_MARKER, 0.0);
    let cut = cut_of(SEEK_RUN_TIME, vec![acting(vec![marker])]);
    app.world_mut().resource_mut::<Cutscenes>().playing = Some(play(cut));
    let stops = |app: &mut App| {
        let hushed: Vec<VoiceSlot> = app
            .world_mut()
            .resource_mut::<Messages<Hush>>()
            .drain()
            .map(|Hush(s)| s)
            .collect();
        let sounds = app
            .world_mut()
            .resource_mut::<Messages<CutsceneSound>>()
            .drain()
            .count();
        (hushed, sounds)
    };
    app.world_mut().resource_mut::<Cutscenes>().skip = true;
    app.update();
    // The skip only sets the clock's target (SeekToNextSkipMarker 0x007CF2E0); the stops are the update that goes
    // there (0x007E4306): not the first, which steps by none (0x007E43CC).
    assert_eq!(stops(&mut app), (vec![], 0));
    let mut cuts = app.world_mut().resource_mut::<Cutscenes>();
    let playing = cuts.playing.as_mut().unwrap();
    assert!(!playing.step(SEEK_FRAME));
    assert!(
        playing.step(SEEK_FRAME),
        "the second update goes to the marker and resets"
    );
    assert!(playing.player.time() >= SEEK_MARKER && !playing.player.clock().has_ended());
    assert!(!playing.player.skipped_to_end(), "a seek leaves +0x1B4 clear");
    // No marker left: the cut ends, and no stop of its own: its sounds are stopped as it is let go (each
    // ActionSound's destructor, 0x007D91A0, by the player's +0x1B4, which the skip set at 0x00691E32).
    app.world_mut().resource_mut::<Cutscenes>().skip = true;
    app.update();
    let cuts = app.world().resource::<Cutscenes>();
    let playing = cuts.playing.as_ref().unwrap();
    assert!(playing.player.is_over());
    assert!(
        playing.player.skipped_to_end(),
        "+0x1B4 set: the release stops the sounds"
    );
    assert_eq!(stops(&mut app).1, 0);
}

/// The skip system with a script cut's player, as the cutscene mode gives `SkipCutsceneMessage` to it.
fn skipping(cut: Option<Cutscene>) -> App {
    let mut app = App::new();
    paragon_core::world::World::install(app.world_mut());
    app.add_message::<crate::input::KeyMessage>()
        .add_message::<crate::audio::music::MusicCommand>()
        .init_resource::<crate::conversation::dialogue::DialogueInput>()
        .init_resource::<crate::ui::video::Movies>()
        .init_resource::<Cutscenes>()
        .add_systems(Update, skip);
    app.world_mut().resource_mut::<Cutscenes>().playing = cut.map(play);
    app
}

/// 0x00691E32 then `CutscenePlayer::Skip` (0x00691E3F): a script cut with no marker skipped ends, and its +0x1B4 is
/// set, so the release stops its sounds and cancels its faces' fades (0x007D9209, 0x007D9944), where a script cut's
/// byte is otherwise clear; and the music hands back to `main`.
#[test]
fn a_script_cut_skipped_to_its_end_stops_its_sounds_as_it_is_let_go() {
    let mut app = skipping(Some(cut_of(10.0, vec![])));
    assert!(
        !app.world()
            .resource::<Cutscenes>()
            .playing
            .as_ref()
            .unwrap()
            .player
            .skipped_to_end(),
        "clear before the skip"
    );
    app.world_mut().write_message(crate::input::KeyMessage::SkipCutscene);
    app.update();
    let playing = app.world().resource::<Cutscenes>().playing.as_ref().unwrap();
    assert!(playing.player.is_over());
    assert!(playing.player.skipped_to_end());
    // The seek with no marker left hands the music back (`SeekToNextSkipMarker` 0x007CF2E0, told by core's port).
    let music: Vec<_> = app
        .world_mut()
        .resource_mut::<Messages<paragon_core::gui::sound::SoundRequest>>()
        .drain()
        .collect();
    assert_eq!(music, [paragon_core::gui::sound::SoundRequest::MusicReturnToMain]);
}

/// 0x00691D98: with no cut's player the skip does nothing.
#[test]
fn a_skip_with_no_cutscene_does_nothing() {
    let mut app = skipping(None);
    app.world_mut().write_message(crate::input::KeyMessage::SkipCutscene);
    app.update();
    assert!(app.world().resource::<Cutscenes>().playing.is_none());
    assert_eq!(
        app.world_mut()
            .resource_mut::<Messages<crate::audio::music::MusicCommand>>()
            .drain()
            .count(),
        0
    );
}

/// Whether the walker still faced away after the first of two settles in a frame, each frame.
#[derive(Resource, Default)]
struct Speeds(Vec<bool>);

/// When a creature is released from a scene in a frame, the frame's first settle after the release shall give it
/// back its walker in that frame, and the release shall be carried out once: a later settle of the frame, or the
/// next frame's, finds nothing more of it. [`ReleaseLookAt` 0x007F2800, its clip played inside the call;
/// `GameModeController::Update` 0x00641F90 makes releases at three places of the frame]
#[test]
fn a_release_is_settled_in_the_frame_it_is_made_and_once() {
    /// The frame whose rules release the creature.
    const RELEASE_FRAME: u32 = 2;
    /// The facing the creature takes between settles, which a settle of its release gives back as it was let go.
    const AWAY: paragon_core::math::Vec3 = paragon_core::math::Vec3::new(0.6, 0.8, 0.0);

    use crate::world::level::Walker;
    use paragon_core::conversation::scene_objects::{ReleasePlay, ReleaseShown};
    let mut rules = paragon_core::world::World::default();
    let area = rules.add(
        ObjectType::Area,
        "a",
        "a",
        rules.module(),
        paragon_core::math::Vec3::ZERO,
    );
    let id = rules.add(ObjectType::Creature, "c", "c", area, paragon_core::math::Vec3::ZERO);
    let mut app = App::new();
    seam::rules_into(app.world_mut(), rules);
    app.insert_resource(crate::world::level::Install(empty_install()))
        .init_resource::<Assets<AnimationGraph>>()
        .init_resource::<Assets<AnimationClip>>()
        .init_resource::<crate::audio::creature_sound::ClipNames>()
        .init_resource::<crate::creature::anim::ClipCache>()
        .init_resource::<Speeds>();
    let drawing =
        crate::scripting::objects::spawn_drawing(app.world_mut(), id, (Transform::IDENTITY, Walker::default()));
    app.world_mut().get_mut::<Walker>(drawing).unwrap().orientation = AWAY;
    let release = move |mut releases: MessageWriter<ReleasePlay>, mut frame: Local<u32>| {
        *frame += 1;
        if *frame == RELEASE_FRAME {
            releases.write(ReleasePlay {
                creature: id,
                shown: ReleaseShown {
                    pause: true,
                    replay: None,
                },
                current: None,
            });
        }
    };
    let walk_again = |mut walkers: Query<&mut Walker>, mut speeds: ResMut<Speeds>| {
        for mut walker in &mut walkers {
            speeds.0.push(walker.orientation == AWAY);
            walker.orientation = AWAY;
        }
    };
    app.add_systems(Update, (release, settle, walk_again, settle).chain());
    for _ in 0..=RELEASE_FRAME {
        app.update();
    }
    assert_eq!(app.world().resource::<Speeds>().0, [true, false, true]);
    assert_eq!(
        app.world().get::<Walker>(drawing).unwrap().orientation,
        AWAY,
        "not settled again"
    );
}

/// An entity currently [`crate::conversation::cutscene::Acting`] in a cutscene is never overwritten by [`settle`],
/// preserving its cutscene [`AnimationPlayer`] clips even if a stale [`ReleasePlay`] message arrived in the same frame.
#[test]
fn settle_does_not_stop_animations_of_an_acting_creature() {
    use crate::conversation::cutscene::Acting;
    use crate::creature::clipset::ClipSet;
    use crate::scripting::performer::Performer;
    use paragon_core::conversation::scene_objects::{ReleasePlay, ReleaseShown};

    let mut rules = paragon_core::world::World::default();
    let area = rules.add(
        ObjectType::Area,
        "a",
        "a",
        rules.module(),
        paragon_core::math::Vec3::ZERO,
    );
    let id = rules.add(ObjectType::Creature, "c", "c", area, paragon_core::math::Vec3::ZERO);
    let mut app = App::new();
    seam::rules_into(app.world_mut(), rules);
    app.insert_resource(crate::world::level::Install(empty_install()))
        .init_resource::<Assets<AnimationGraph>>()
        .init_resource::<Assets<AnimationClip>>()
        .init_resource::<crate::audio::creature_sound::ClipNames>()
        .init_resource::<crate::creature::anim::ClipCache>()
        .add_systems(Update, settle);

    let pause_node = AnimationNodeIndex::new(1);
    let pose_node = AnimationNodeIndex::new(2);
    let mut player = AnimationPlayer::default();
    player.play(pose_node);
    let drawing = crate::scripting::objects::spawn_drawing(
        app.world_mut(),
        id,
        (
            Transform::IDENTITY,
            Acting,
            player,
            ClipSet::default(),
            Performer::new(pause_node, Default::default()),
        ),
    );
    app.world_mut()
        .resource_mut::<Messages<ReleasePlay>>()
        .write(ReleasePlay {
            creature: id,
            shown: ReleaseShown {
                pause: true,
                replay: None,
            },
            current: None,
        });

    app.update();

    let player = app.world().get::<AnimationPlayer>(drawing).unwrap();
    assert!(
        player.is_playing_animation(pose_node),
        "cutscene pose clip must remain active on Acting entity"
    );
    assert!(
        !player.is_playing_animation(pause_node),
        "settle must not play PAUSE_ROW on Acting entity"
    );

    // Reapplying the ambient gesture at release starts it once. The last argument of
    // SetCurrentAnimation (0x00A5FCC0) controls root motion, not looping.
    app.world_mut().entity_mut(drawing).remove::<Acting>();
    app.world_mut()
        .get_mut::<Performer>(drawing)
        .unwrap()
        .clips
        .insert(148, (pose_node, 1.0));
    app.world_mut().write_message(ReleasePlay {
        creature: id,
        shown: ReleaseShown {
            pause: false,
            replay: None,
        },
        current: Some(148),
    });
    app.update();
    let player = app.world().get::<AnimationPlayer>(drawing).unwrap();
    assert_eq!(
        player.animation(pose_node).unwrap().repeat_mode(),
        bevy::animation::RepeatAnimation::Never
    );
}

/// A three-frame advance at 30 fps crosses the entire 0.20–0.25 s impact.
/// Its burst must reach the emitter even though only the duration clip is still live.
#[test]
fn finding_byron_keeps_the_pool_burst_across_a_short_impact() {
    use super::drawing::draw_step;
    use crate::conversation::cutscene::loading::{prepare, read_cut};
    use crate::render::vfx::{
        CutsceneVfxDrive,
        asset::EffectAsset,
        emitter::EmitterSim,
        playing::{VisualEffect, advance_effects, life_of},
    };
    use bevy::ecs::world::CommandQueue;
    use paragon_core::rendering::emitter::sim::{Frame, Lcg};

    let Some(install) = crate::test_support::install() else {
        return;
    };
    let mut playing = play(read_cut(&install, "bhn100cs_finding_byron").unwrap());
    assert_eq!(playing.cut.fps, 30);
    let pool = playing
        .cut
        .actors
        .iter()
        .position(|a| a.model == "fxa_bl_pool_s_p")
        .unwrap();

    let model = paragon_assets::Effect::parse(&install.read("fxa_bl_pool_s_p.mmh").unwrap()).unwrap();
    let item = model.items.iter().position(|i| i.name == "s_po_deca_f").unwrap();
    let asset = std::sync::Arc::new(EffectAsset {
        effect: model,
        ..default()
    });
    let bp = asset.emitter(item).unwrap();
    let mut app = App::new();
    app.init_resource::<Time<crate::frame::Animation>>()
        .init_resource::<Assets<crate::render::material::effects::DaoVfxMesh>>();
    seam::rules_into(app.world_mut(), paragon_core::world::World::default());
    app.insert_resource(crate::world::level::Install(install))
        .init_resource::<Assets<AnimationGraph>>()
        .init_resource::<Assets<AnimationClip>>()
        .init_resource::<crate::audio::creature_sound::ClipNames>()
        .init_resource::<crate::creature::anim::ClipCache>()
        .init_resource::<Dialogue>()
        .init_resource::<Cutscenes>()
        .add_message::<crate::audio::creature_sound::ClipSound>();
    let world = app.world_mut();
    let entity = world.spawn((Transform::default(), CutsceneVfxDrive::default())).id();
    let mut fx = VisualEffect::new(asset.clone(), life_of(&asset, true), entity, entity);
    fx.cutscene_actor = Some(entity);
    fx.emitters.push(EmitterSim::bare(item, bp));
    let effect = world.spawn(fx).id();
    let mut rng = Lcg::default();
    playing.actors[pool].entity = Some(entity);
    world.resource_mut::<Cutscenes>().playing = Some(playing);
    world.run_system_cached(prepare).unwrap();
    let mut playing = world.resource_mut::<Cutscenes>().playing.take().unwrap();
    playing.step(0.0);
    playing.step(0.0);

    let mut later = CommandQueue::default();
    for (frames, at) in [(2.0, 2_u8), (3.0, 5), (3.0, 8), (1.0, 9)] {
        let sought = playing.step(frames / 30.0);
        assert!(!sought);
        assert!((playing.stepped - f32::from(at) / 30.0).abs() < 1e-5);
        world
            .run_system_cached_with(draw_step, (&mut playing, &mut later, sought))
            .unwrap();
        later.apply(world);
        let drive = world.get::<CutsceneVfxDrive>(entity).unwrap();
        if at == 8 {
            assert_eq!(drive.clips.len(), 1);
            assert_eq!(drive.clips[0].file, "fxa_bl_pool_s_p.dura.ani");
        }
        let dt = frames / 30.0;
        crate::frame::step_animation_clock(
            &mut world.resource_mut::<Time<crate::frame::Animation>>(),
            dt,
            1.0,
            false,
        );
        world.run_system_cached(advance_effects).unwrap();
        let mut fx = world.get_mut::<VisualEffect>(effect).unwrap();
        let frame = Frame {
            step: fx.step,
            real_seconds: dt,
            physics_seconds: dt,
            node: default(),
            carrier: default(),
            orientation: paragon_core::math::Quat::IDENTITY,
            target: None,
            emit: true,
            seen: true,
            opacity: 1.0,
            teleported: false,
            presimulate: 0.0,
            eye: default(),
            scale: 1.0,
        };
        let sim = &mut fx.emitters[0];
        assert_eq!(sim.is_armed(), at == 8, "frame {at}");
        sim.update(bp, &frame, None, &mut rng);
        assert_eq!(sim.particles().len(), usize::from(at >= 8), "frame {at}");
    }
}
