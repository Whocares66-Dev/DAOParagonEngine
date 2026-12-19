//! Dialogue and cutscene plugins together, including the extra binding pass after a choice.
use crate::audio::{self, Hush, Speak, VoiceBegan, VoiceSlot};
use crate::camera::CameraDriver;
use crate::conversation::cutscene::{Acting, CutscenePlugin, Cutscenes, Figure};
use crate::conversation::dialogue::{DialoguePlugin, RealConversation, talks::Talks};
use crate::conversation::dialogue::{
    open_conversation::{Dialogue, RepliesHeld},
    rules_host::talk,
};
use crate::input::KeyMessage;
use crate::scripting::{ScriptCache, objects::spawn_drawing, rules};
use crate::world::level::{AreaToShow, Install};
use bevy::prelude::*;
use paragon_core::conversation::cutscene::actions::ActionKind;
use paragon_core::conversation::dialogue_mode::DialogueMode;
use paragon_core::conversation::{Files, file::ConversationFile};
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::gui::{ConversationRequest, GameMode};
use paragon_core::world::state::object::ObjectType;
use paragon_formats::conversation::{Conversation, Line};
use paragon_formats::conversation::{Cut, Kind};
use paragon_formats::gff4::{LIST, Type};
use paragon_formats::gff4_writer::{FieldSpec as Field, Writer};
use paragon_formats::plot::LocalisedString;
use std::sync::Arc;
use std::time::Duration;

/// A line of the test's conversation; `text` `u32::MAX` for none. A line with a strref carries the string as its own
/// embedded text: the fixture install has no talk tables, and a strref they do not hold reads as empty
/// (`LocString::Resolve` 0x004D1D50 assigns "" where `CTlkTable::GetString` 0x004E4990 finds nothing), which would make
/// an NPC line passed over (`OfferReplies` 0x007F1A40) and a reply a continue taken by itself (`Update` 0x0068DDD0).
fn line(kind: Kind, text: u32, next: Option<u32>) -> Line {
    Line {
        kind,
        text: (text != u32::MAX).then_some(LocalisedString {
            strref: text,
            text: format!("Line {text}."),
        }),
        children: next.into_iter().collect(),
        no_vo_in_game: Some(1),
        animation: Some(u32::MAX),
        speaker: None,
        listener: None,
        icon: None,
        visibility: Some(0),
        ambient: None,
        condition: None,
        action: None,
        cut: None,
        skip: None,
        fast_path: None,
        revert_animation: None,
        slide_show_texture: None,
        stage_name: None,
        stage_at_current_location: None,
        switches: vec![],
    }
}

fn cut_line(next: Option<u32>) -> Line {
    Line {
        cut: Some(Cut::Named(Some("scene.cut".into()))),
        ..line(Kind::Npc, 10, next)
    }
}

struct Library(Conversation);
impl Files for Library {
    fn open(&self, name: &str) -> Option<Arc<ConversationFile>> {
        Some(Arc::new(paragon_data::conversations::file_of(name, &self.0)))
    }
    fn text_empty(&self, id: u32) -> bool {
        id == u32::MAX
    }
}

enum Track {
    Empty,
    LinkFigure,
    LinkPlayer,
    Marker,
    Voice,
    Lines,
}

/// A named cut read by the installed resource path. The two link tracks differ only in their
/// target's ownership and stop time. A voice with no mapped speaker starts without a face.
fn scene(track: Track) -> Vec<u8> {
    let mut w = Writer::new("CUT", "V0.1");
    let action = w.add_template(
        "ACTN",
        &[
            Field::scalar(5300, Type::U8),
            Field::scalar(5301, Type::F32),
            Field::scalar(5302, Type::F32),
            Field::scalar(5630, Type::U32),
            Field::scalar(5631, Type::S32),
            Field::scalar(22, Type::TlkString),
            Field::scalar(5563, Type::String),
        ],
    );
    let actor = w.add_template(
        "ACTR",
        &[
            Field::scalar(5201, Type::U32),
            Field::scalar(5216, Type::String),
            Field::scalar(5202, Type::String),
            Field::of_struct(5206, action, LIST),
        ],
    );
    let root = w.root(
        "CUT",
        &[
            Field::scalar(5000, Type::F32),
            Field::scalar(5018, Type::U8),
            Field::of_struct(5200, actor, LIST),
        ],
    );
    let linked = matches!(track, Track::LinkFigure | Track::LinkPlayer);
    let temporary = matches!(track, Track::LinkFigure);
    let voiced = matches!(track, Track::Voice);
    w.f32(
        root,
        5000,
        match track {
            Track::Empty => 1.,
            Track::LinkFigure => 8.,
            _ => 5.,
        },
    );
    w.u8(root, 5018, u8::from(voiced));
    if matches!(track, Track::Empty) {
        return w.save();
    }
    let actors = w.structs(root, 5200, if linked || matches!(track, Track::Lines) { 2 } else { 1 });
    w.u32(actors[0], 5201, 1);
    if matches!(track, Track::Lines) {
        w.string(actors[0], 5216, "offscreen");
        w.u32(actors[1], 5201, 2);
        w.string(actors[1], 5216, "PLAYER");
        let first = w.structs(actors[0], 5206, 1);
        let next = w.structs(actors[1], 5206, 2);
        for (action, at, text) in [(first[0], 0.5, 10), (next[0], 1.5, 12), (next[1], 2.5, u32::MAX)] {
            w.u8(action, 5300, ActionKind::SpeakLine as u8);
            w.f32(action, 5301, at);
            w.f32(action, 5302, at + 0.75);
            w.u32(action, 22, text);
            if text == 10 {
                w.string(action, 5563, "voice");
            }
        }
        return w.save();
    }
    let actions = w.structs(actors[0], 5206, if voiced { 2 } else { 1 });
    let first = actions[0];
    w.f32(first, 5301, 0.);
    if linked {
        w.string(actors[0], 5216, "OWNER");
        w.u32(actors[1], 5201, 7);
        if temporary {
            w.string(actors[1], 5202, "prop");
        } else {
            w.string(actors[1], 5216, "PLAYER");
        }
        w.u8(first, 5300, ActionKind::LinkToActor as u8);
        w.f32(first, 5302, if temporary { 6. } else { 1. });
        w.u32(first, 5630, 7);
        w.i32(first, 5631, -1);
    } else {
        if voiced {
            w.u8(first, 5300, ActionKind::SpeakLine as u8);
            w.u32(first, 22, 10);
            w.string(first, 5563, "voice");
        }
        let marker = *actions.last().unwrap();
        w.u8(marker, 5300, ActionKind::SkipMarker as u8);
        w.f32(marker, 5301, 4.5);
        w.f32(marker, 5302, 4.5);
    }
    w.save()
}

// Bindings publish after First rotates the message buffers. A write before app.update()
// would age out one frame earlier and hide a stale reader.
#[derive(Resource, Default)]
struct Press(Option<KeyMessage>);

struct Stage {
    app: App,
    root: Entity,
    owner: Entity,
    player: Entity,
}
impl Stage {
    fn new(lines: Vec<Line>, bytes: Option<Vec<u8>>) -> Self {
        let install = if let Some(bytes) = bytes {
            let install = crate::test_support::fresh_empty_install();
            install.add_virtual_file("test", "scene.cut", bytes);
            install
        } else {
            crate::test_support::empty_install()
        };
        let mut state = paragon_core::world::World::default();
        let area = state.add(ObjectType::Area, "a", "a", state.module(), default());
        let hero = state.hero();
        state.put_in_area(hero, area);
        let owner = state.add(
            ObjectType::Creature,
            "owner",
            "owner",
            area,
            paragon_core::math::Vec3::new(1., 0., 0.),
        );
        let mut app = App::new();
        rules::rules_into(app.world_mut(), state);
        app.insert_resource(Install(install))
            .insert_resource(AreaToShow(None))
            .insert_resource(RealConversation)
            .insert_resource(audio::Voices(Arc::new(audio::Tone(audio::Pcm::tone(330., 5., 8000)))))
            .init_resource::<Talks>()
            .init_resource::<ScriptCache>()
            .init_resource::<Time>()
            .init_resource::<Time<crate::frame::Frame>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Assets<AnimationGraph>>()
            .init_resource::<Assets<AnimationClip>>()
            .init_resource::<audio::creature_sound::ClipNames>()
            .init_resource::<crate::creature::anim::ClipCache>()
            .init_resource::<crate::ui::video::Movies>()
            .init_resource::<crate::camera::GameCamera>()
            .init_resource::<CameraDriver>()
            .init_resource::<crate::render::pillarbox::Pillarbox>()
            .init_resource::<crate::render::shadow::Reach>()
            .init_resource::<paragon_core::rendering::frame_effects::FrameEffects>()
            .init_resource::<Assets<audio::Pcm>>()
            .add_message::<KeyMessage>()
            .init_resource::<Press>()
            .add_systems(
                PreUpdate,
                |mut press: ResMut<Press>, mut keys: MessageWriter<KeyMessage>| {
                    if let Some(key) = press.0.take() {
                        keys.write(key);
                    }
                },
            )
            .add_message::<audio::creature_sound::ClipSound>()
            .add_message::<audio::creature_sound::StopAllSounds>()
            .add_message::<audio::music::MusicCommand>()
            .add_message::<crate::render::render_path::SetFogOverride>()
            .add_message::<Hush>()
            .add_message::<Speak>()
            .add_message::<audio::StartVoice>()
            .add_message::<audio::RestartVoice>()
            .add_message::<VoiceBegan>()
            .add_message::<audio::VoiceAnswered>()
            .init_resource::<audio::VoiceQueue>()
            .add_systems(
                PostUpdate,
                (
                    audio::speak.in_set(audio::VoiceDecideSet),
                    (|| None::<u32>).pipe(audio::sound_voices),
                )
                    .chain(),
            )
            .add_plugins((DialoguePlugin, CutscenePlugin));
        crate::camera::rig::register_driver(&mut app);
        let world = app.world_mut();
        world
            .resource_mut::<GameModeController>()
            .set_mode_for_test(GameMode::Dialog);
        let root = world.spawn(Transform::IDENTITY).id();
        let drawing = spawn_drawing(world, owner, (Transform::from_xyz(1., 0., 0.), ChildOf(root)));
        let player = spawn_drawing(world, hero, (Transform::IDENTITY, ChildOf(root)));
        let library = Library(Conversation {
            lines: lines.into_iter().map(Some).collect(),
            starts: vec![0],
            voice_bank: Some("voice".into()),
            ..default()
        });
        let mut dialogue = Dialogue::default();
        talk(world, |host| {
            let mut host = paragon_core::conversation::walk::Talk {
                world: host.world,
                scripts: host.scripts,
                files: &library,
            };
            let mut barks = default();
            let request = ConversationRequest {
                owner,
                other: hero,
                file: "talk".into(),
                ..default()
            };
            assert!(dialogue.mode.accept(&mut host, &mut barks, request, None));
            dialogue.mode.enter(&mut host, &mut barks);
        })
        .unwrap();
        assert_eq!(dialogue.mode.shown_line(), Some(0));
        dialogue.set_source_for_test(library.0);
        app.insert_resource(dialogue);
        Self {
            app,
            root,
            owner: drawing,
            player,
        }
    }

    fn after_choice(track: Track, text: u32) -> Self {
        let mut s = Self::new(
            vec![
                line(Kind::Npc, 11, Some(1)),
                line(Kind::Player, text, Some(2)),
                cut_line(None),
            ],
            Some(scene(track)),
        );
        s.offer();
        s
    }
    fn mode(&self) -> &DialogueMode {
        &self.app.world().resource::<Dialogue>().mode
    }
    fn playing(&self) -> &crate::conversation::cutscene::Playing {
        self.app
            .world()
            .resource::<Cutscenes>()
            .playing
            .as_ref()
            .expect("line player")
    }
    fn tick(&mut self, frames: usize) {
        for _ in 0..frames {
            let dt = Duration::from_millis(100);
            self.app.world_mut().resource_mut::<Time>().advance_by(dt);
            self.app
                .world_mut()
                .resource_mut::<Time<crate::frame::Frame>>()
                .advance_by(dt);
            self.app.update();
        }
    }
    fn press(&mut self, key: KeyMessage) {
        self.app.world_mut().resource_mut::<Press>().0 = Some(key);
        self.tick(1);
    }
    fn offer(&mut self) {
        let mut offers = 0;
        let mut ready = false;
        for _ in 0..20 {
            self.tick(1);
            let offered = self.mode().offered() && !self.app.world().resource::<RepliesHeld>().0;
            offers += usize::from(offered && !ready);
            ready = offered;
        }
        assert_eq!(offers, 1, "reply offers in two seconds");
        assert_eq!(self.mode().replies().len(), 1);
    }
    fn parent(&self) -> Entity {
        self.app.world().get::<ChildOf>(self.owner).unwrap().parent()
    }
}

#[test]
fn revisiting_cut_after_noncut_restarts_line_player() {
    let mut s = Stage::new(
        vec![
            cut_line(Some(1)),
            line(Kind::Player, 20, Some(2)),
            line(Kind::Npc, 11, Some(3)),
            line(Kind::Player, 21, Some(0)),
        ],
        Some(scene(Track::Empty)),
    );
    s.offer();
    assert!(s.playing().player.clock().has_ended());
    s.press(KeyMessage::SelectResponse(0));
    assert_eq!(s.mode().shown_line(), Some(2));
    assert!(s.app.world().resource::<Cutscenes>().playing.is_none());
    s.offer();
    s.press(KeyMessage::SelectResponse(0));
    assert_eq!(s.mode().shown_line(), Some(0));
    assert_eq!(s.playing().player.time(), 0.);
    s.offer();
    assert!(s.playing().player.clock().has_ended());
}

#[test]
fn direct_repeat_restarts_line_player() {
    let mut s = Stage::new(
        vec![cut_line(Some(1)), line(Kind::Player, 20, Some(0))],
        Some(scene(Track::Empty)),
    );
    s.offer();
    assert!(s.playing().player.clock().has_ended());
    s.press(KeyMessage::SelectResponse(0));
    assert_eq!(s.playing().player.time(), 0.);
    s.offer();
}

fn fallback(bytes: Option<Vec<u8>>, choice: bool) {
    let mut lines = vec![];
    if choice {
        lines.extend([line(Kind::Npc, 11, Some(1)), line(Kind::Player, 20, Some(2))]);
    }
    let index = lines.len() as u32;
    lines.extend([cut_line(Some(index + 1)), line(Kind::Player, 21, None)]);
    let mut s = Stage::new(lines, bytes);
    if choice {
        s.offer();
        s.press(KeyMessage::SelectResponse(0));
    }
    if !choice {
        s.tick(1);
    }
    assert_eq!(s.mode().shown_line(), Some(index));
    assert_eq!(s.mode().npc_text(), (10, Some("Line 10.")));
    assert!(s.app.world().resource::<Cutscenes>().playing.is_none());
    assert_eq!(*s.app.world().resource::<CameraDriver>(), CameraDriver::Line);
    s.offer();
    s.press(KeyMessage::SelectResponse(0));
    assert!(!s.mode().is_playing());
}

#[test]
fn missing_or_malformed_line_cut_falls_back_and_offers_replies() {
    for choice in [false, true] {
        for bytes in [None, Some(vec![0; 32])] {
            fallback(bytes, choice);
        }
    }
}

#[test]
fn one_escape_does_not_seek_next_line_cut() {
    let mut s = Stage::after_choice(Track::Marker, u32::MAX);
    s.press(KeyMessage::SkipDialog);
    assert_eq!(s.mode().shown_line(), Some(2));
    assert_eq!(s.playing().player.time(), 0.);
    s.tick(2);
    assert!(s.playing().player.time() < 1. && !s.playing().player.skipped_to_end());
    s.press(KeyMessage::SkipDialog);
    assert!(s.playing().player.time() >= 4.5);
}

#[test]
fn skip_detaches_mapped_actor_before_despawning_cut_figure() {
    let mut s = Stage::new(vec![cut_line(None)], Some(scene(Track::LinkFigure)));
    s.tick(12);
    let target = s.parent();
    assert!(s.app.world().get::<Figure>(target).is_some());
    assert!(s.app.world().get::<Acting>(s.owner).is_some());
    s.press(KeyMessage::SkipDialog);
    assert!(!s.mode().is_playing());
    assert_eq!(s.parent(), target);
    // This stage has no world pass. Run the controller switch that leaves dialogue.
    crate::conversation::mode_host::begin_frame(s.app.world_mut(), 1.4, 0.1, 0.1);
    assert!(!s.mode().holds_conversation());
    assert!(s.app.world().get_entity(target).is_err());
    assert!(s.app.world().get_entity(s.owner).is_ok(), "persistent drawing lost");
    assert_eq!(s.parent(), s.root);
    assert!(s.app.world().get::<Acting>(s.owner).is_none());
}

#[test]
fn choice_started_link_restores_parent_when_track_expires() {
    let mut s = Stage::after_choice(Track::LinkPlayer, 20);
    assert_eq!(s.parent(), s.root);
    s.press(KeyMessage::SelectResponse(0));
    assert_eq!(s.parent(), s.player);
    s.tick(12);
    assert!(s.playing().player.time() > 1.);
    assert_eq!(s.parent(), s.root);
}

#[test]
fn seek_clears_line_voice_wait_before_cut_completion() {
    let mut s = Stage::new(
        vec![Line {
            no_vo_in_game: Some(0),
            ..cut_line(None)
        }],
        Some(scene(Track::Voice)),
    );
    let sounding = |s: &mut Stage| {
        let world = s.app.world_mut();
        world.query::<&audio::Speaking>().iter(world).any(|v| v.0.is_line_cut())
    };
    s.tick(12);
    assert!(sounding(&mut s));
    assert!(s.mode().voice_speaking(1.2) && !s.mode().voice_speaking(7.));
    s.press(KeyMessage::SkipDialog);
    assert!(s.playing().player.time() >= 4.5);
    assert!(!sounding(&mut s));
    assert!(!s.mode().voice_speaking(1.3));
    s.tick(6);
    assert!(!s.mode().is_playing());
}

#[test]
fn idle_skip_cutscene_does_not_skip_new_script_cut() {
    use super::super::tests_support::{cut_of, play};
    let mut s = Stage::new(vec![line(Kind::Npc, 11, None)], None);
    s.offer();
    s.press(KeyMessage::SkipDialog);
    assert!(!s.mode().is_playing());
    s.tick(3);
    s.press(KeyMessage::SkipCutscene);
    s.app
        .world_mut()
        .resource_mut::<GameModeController>()
        .set_mode_for_test(GameMode::Cutscene);
    s.app.world_mut().resource_mut::<Cutscenes>().playing = Some(play(cut_of(5., vec![])));
    s.tick(1);
    assert!(!s.playing().player.skipped_to_end());
}

fn choice_with_available_voice(bytes: Option<Vec<u8>>) -> Stage {
    let mut s = Stage::new(
        vec![
            line(Kind::Npc, 11, Some(1)),
            line(Kind::Player, 20, Some(2)),
            Line {
                no_vo_in_game: Some(0),
                ..cut_line(Some(3))
            },
            line(Kind::Player, 21, None),
        ],
        bytes,
    );
    s.offer();
    s
}

/// One DLG node can carry several timed lines (bdn120_harrowmont 25, for example).
#[test]
fn line_cut_updates_the_movie_per_speech_action_without_advancing_the_dialogue() {
    let mut s = choice_with_available_voice(Some(scene(Track::Lines)));
    s.press(KeyMessage::SelectResponse(0));
    let presentation = s.mode().presentation();
    let speaker = s.mode().speaker().unwrap();
    assert_eq!(s.mode().shown_line(), Some(2));
    assert_eq!(s.mode().cut_speaker_tag(), Some("owner"));
    assert_eq!(s.mode().npc_text(), (11, Some("Line 11.")), "before the first cue");
    assert!(!s.mode().has_voice());
    s.tick(10);
    assert_eq!(s.mode().npc_text(), (10, None));
    assert_eq!(s.mode().cut_speaker_tag(), Some("offscreen"));
    assert!(s.mode().has_voice());
    s.tick(10);
    assert_eq!(s.mode().npc_text(), (12, None));
    assert_eq!(s.mode().cut_speaker_tag(), Some("player"));
    assert_eq!(s.mode().speaker(), Some(speaker));
    assert!(
        s.mode()
            .voice_speaking(s.app.world().resource::<Time<crate::frame::Frame>>().elapsed_secs())
    );
    assert!(!s.mode().has_voice());
    assert!(!s.mode().offered());

    #[cfg(any(feature = "gui", feature = "remote"))]
    {
        use paragon_formats::{talk_tables, tlk};
        let mut tables = talk_tables::TalkTables::new();
        tables.push(talk_tables::Entry {
            name: "test".into(),
            file: "test".into(),
            female: false,
            table: Arc::new(tlk::Table::parse(tlk::encode(&[(12, Some("Second cue"))])).unwrap()),
        });
        let talks = Talks::from_tables(tables);
        let dialogue = s.app.world().resource::<Dialogue>();
        #[cfg(feature = "gui")]
        {
            let view = dialogue.shown(&talks, false, 0.).unwrap();
            assert_eq!(view.line, "Second cue");
            assert!(!view.has_voice && view.responses.is_empty());
        }
        #[cfg(feature = "remote")]
        {
            let (speaker, text, _) = dialogue.view(&talks).unwrap();
            assert_eq!(speaker, "player");
            assert_eq!(text, "Second cue");
        }
    }

    s.tick(10);
    assert_eq!(s.mode().npc_text(), (u32::MAX, None), "empty cue clears the text");
    assert_eq!(s.mode().presentation(), presentation);
    assert!(!s.mode().offered());
    s.tick(25);
    assert_eq!(s.mode().presentation(), presentation);
    assert!(s.mode().offered());
    assert_eq!(s.mode().replies()[0].line(), Some(3));
}

#[test]
fn cut_reports_a_finished_voice_to_the_movie_while_replies_are_held() {
    let mut s = choice_with_available_voice(Some(scene(Track::Lines)));
    s.app
        .insert_resource(audio::Voices(Arc::new(audio::Tone(audio::Pcm::tone(330., 0.2, 8000)))));
    s.press(KeyMessage::SelectResponse(0));
    s.tick(12);
    assert!(s.app.world().resource::<RepliesHeld>().0);
    assert!(s.mode().voice_over());
    assert_eq!(s.mode().npc_text(), (10, None));
    s.tick(8);
    assert_eq!(s.mode().npc_text(), (12, None));
    assert!(!s.mode().voice_over());
    assert!(!s.mode().offered());
}

#[test]
fn silent_cue_drops_the_wait_for_a_voice_that_never_started() {
    let mut s = choice_with_available_voice(Some(scene(Track::Lines)));
    s.press(KeyMessage::SelectResponse(0));
    let mode = &mut s.app.world_mut().resource_mut::<Dialogue>().into_inner().mode;
    let presentation = mode.presentation().unwrap();
    mode.set_cut_npc_line(presentation, Some(10), None, None, true);
    assert!(mode.voice_speaking(100.));
    mode.set_cut_npc_line(
        presentation,
        None,
        Some("Silent".into()),
        Some("offscreen".into()),
        false,
    );
    assert_eq!(mode.npc_text(), (u32::MAX, Some("Silent")));
    assert!(!mode.has_voice());
    assert!(!mode.voice_speaking(100.));
}

#[test]
fn first_cut_starts_blank_and_shows_text_even_when_voice_is_disabled() {
    let mut s = Stage::new(vec![cut_line(None)], Some(scene(Track::Lines)));
    s.app.insert_resource(audio::Voices(Arc::new(audio::Silent)));
    s.tick(2);
    assert_eq!(s.mode().npc_text(), (u32::MAX, None));
    assert!(s.mode().has_voice(), "BeginConversation initializes HasVO");
    s.tick(8);
    assert_eq!(s.mode().npc_text(), (10, None));
    assert!(!s.mode().has_voice());
    s.tick(12);
    assert_eq!(s.mode().npc_text(), (12, None));
}

#[test]
fn silent_cut_after_choice_ignores_ordinary_voice() {
    let mut s = choice_with_available_voice(Some(scene(Track::Empty)));
    s.press(KeyMessage::SelectResponse(0));
    assert_eq!(s.playing().player.time(), 0.);
    assert!(!s.mode().has_voice());
    s.offer();
}

#[test]
fn voice_started_by_choice_cut_keeps_its_deadline() {
    let mut s = choice_with_available_voice(Some(scene(Track::Voice)));
    let mut speaks = s.app.world().resource::<Messages<Speak>>().get_cursor_current();
    s.press(KeyMessage::SelectResponse(0));
    for _ in 0..3 {
        if speaks
            .read(s.app.world().resource::<Messages<Speak>>())
            .any(|s| s.slot.is_line_cut())
        {
            let now = s.app.world().resource::<Time<crate::frame::Frame>>().elapsed_secs();
            assert!(s.mode().voice_speaking(now));
            s.tick(1);
            assert!(s.mode().voice_speaking(now + 4.));
            assert!(!s.mode().voice_speaking(now + 6.));
            return;
        }
        s.tick(1);
    }
    panic!("cut did not request its voice");
}

#[test]
fn failed_cut_after_choice_voices_the_ordinary_line_once() {
    let mut s = choice_with_available_voice(None);
    rules::rules_mut(s.app.world_mut()).clear_look_at_writes();
    let mut speaks = s.app.world().resource::<Messages<Speak>>().get_cursor_current();
    s.press(KeyMessage::SelectResponse(0));
    assert_eq!(s.mode().shown_line(), Some(2));
    let world = rules::rules(s.app.world());
    let speaker = s.mode().speaker().unwrap();
    for (id, target) in [(speaker, world.hero()), (world.hero(), speaker)] {
        let writes = world.look_at_written(id).unwrap();
        assert_eq!(writes.switches(), [true]);
        assert_eq!(writes.conversation_targets().last(), Some(&Some(target)));
    }
    let mut clips = Vec::new();
    for _ in 0..5 {
        clips.extend(
            speaks
                .read(s.app.world().resource::<Messages<Speak>>())
                .filter(|s| s.slot == VoiceSlot::Conversation)
                .map(|s| s.clip.seconds),
        );
        s.tick(1);
    }
    assert_eq!(clips, [5.0]);
    assert!(!s.mode().offered());
    s.tick(50);
    assert!(s.mode().offered());
}

/// ShowLine only skips PlayVoice for NoVOIngame (0x0068E916). A missing
/// recording still stops this speaker's bark, leaving another creature alone.
#[test]
fn missing_dialogue_clip_interrupts_its_speaker_but_no_vo_skips_play_voice() {
    for no_voice in [false, true] {
        let mut npc = line(Kind::Npc, 11, Some(1));
        npc.no_vo_in_game = Some(u8::from(no_voice));
        let mut s = Stage::new(vec![npc, line(Kind::Player, 20, None)], None);
        let speaker = s.mode().speaker().unwrap();
        let hero = rules::rules(s.app.world()).hero();
        let world = s.app.world_mut();
        world.insert_resource(audio::Voices(Arc::new(audio::Silent)));
        let bark = world
            .spawn((audio::Speaking(VoiceSlot::Bark(s.owner)), audio::VoiceSpeaker(speaker)))
            .id();
        let other = world
            .spawn((audio::Speaking(VoiceSlot::Bark(s.player)), audio::VoiceSpeaker(hero)))
            .id();
        s.tick(1);
        assert_eq!(s.app.world().get_entity(bark).is_ok(), no_voice);
        assert!(s.app.world().get_entity(other).is_ok());
    }
}

/// During face pre-roll the dialogue waits for the model's event. Cancelling
/// the pending line cannot leave it waiting for a StartVoice that never arrives.
#[test]
fn dialogue_wait_ends_when_its_pending_voice_is_stopped_or_replaced() {
    for replace in [false, true] {
        let mut npc = line(Kind::Npc, 11, Some(1));
        npc.no_vo_in_game = Some(0);
        let mut s = Stage::new(vec![npc, line(Kind::Player, 20, None)], None);
        s.tick(1);
        assert!(s.mode().voice_speaking(100.0));
        let speaker = s.mode().speaker().unwrap();
        let world = s.app.world_mut();
        world.write_message(paragon_core::animation::play::StopVoice {
            object: speaker,
            cancel_fade: true,
        });
        if replace {
            let slot = VoiceSlot::Bark(s.owner);
            let clip = world.resource::<audio::Voices>().voice("bank", 20, false).unwrap();
            world.write_message(Speak {
                slot,
                speaker: Some(speaker),
                clip,
                reverb: String::new(),
                keep_previous: Some(true),
                face_level: Speak::VOICE_LEVEL,
                actor_entity: None,
                cut_emitter: None,
            });
            world.write_message(audio::StartVoice { slot });
        }
        s.tick(2);
        assert_eq!(s.mode().voice_speaking(1.0), replace);
        assert!(!s.mode().voice_speaking(6.0));
    }
}

/// A loose voice sample with no matching event gets a refusal from PlayVoice (0x00A5DA60).
/// ShowLine (0x0068E250) has no voice to wait for and offers the reply immediately.
#[test]
fn a_refused_dialogue_voice_does_not_hold_the_reply() {
    struct SampleOnly;
    impl audio::VoiceSource for SampleOnly {
        fn voice(&self, _: &str, _: u32, _: bool) -> Option<audio::VoiceClip> {
            Some(audio::VoiceClip {
                line: "sample".into(),
                event: None,
                seconds: 5.0,
                tone: None,
            })
        }
    }

    let mut npc = line(Kind::Npc, 11, Some(1));
    npc.no_vo_in_game = Some(0);
    let mut s = Stage::new(vec![npc, line(Kind::Player, 20, None)], None);
    let install = s.app.world().resource::<Install>().0.clone();
    s.app.insert_resource(audio::Voices(Arc::new(SampleOnly)));
    s.app
        .insert_resource(audio::mixer::Mixer::new(Arc::new(audio::InstallVoices::from_install(
            install,
        ))));
    s.tick(1);
    assert!(!s.mode().has_voice());
    assert!(!s.mode().voice_speaking(0.1));
    assert!(s.mode().offered());
    s.press(KeyMessage::SelectResponse(0));
    assert!(!s.mode().is_playing());
}

/// Only TakeReply 0x0068D8F0 plays the revert, never AbortConversation 0x0068F470.
#[test]
fn aborting_a_line_does_not_play_its_revert() {
    use paragon_core::animation::play::RowPlay as PlayRow;
    let mut npc = line(Kind::Npc, 7, None);
    npc.revert_animation = Some(1);
    let mut stage = Stage::new(vec![npc], None);
    stage.app.add_message::<PlayRow>();
    stage.tick(1);
    stage.app.world_mut().resource_mut::<Messages<PlayRow>>().clear();
    stage.app.insert_resource(Dialogue::default());
    stage.tick(1);
    assert!(stage.app.world().resource::<Messages<PlayRow>>().is_empty());
}

/// `ActionSpeakLine::Update` (0x007CF840) never checks the owning DLG line's `NoVOIngame`; only the action's own
/// field 5565 (`CutsceneActionSpeakLineNoVOIngame`, 0x007DC2A7) suppresses its voice.
#[test]
fn line_cut_speak_line_ignores_dlg_no_vo_in_game_and_honors_action_flag() {
    let mut w = Writer::new("CUT", "V0.1");
    let action = w.add_template(
        "ACTN",
        &[
            Field::scalar(5300, Type::U8),
            Field::scalar(5301, Type::F32),
            Field::scalar(5302, Type::F32),
            Field::scalar(22, Type::TlkString),
            Field::scalar(5563, Type::String),
            Field::scalar(5565, Type::U8),
        ],
    );
    let actor = w.add_template(
        "ACTR",
        &[
            Field::scalar(5201, Type::U32),
            Field::scalar(5216, Type::String),
            Field::of_struct(5206, action, LIST),
        ],
    );
    let root = w.root(
        "CUT",
        &[Field::scalar(5000, Type::F32), Field::of_struct(5200, actor, LIST)],
    );
    w.f32(root, 5000, 4.0);
    let actors = w.structs(root, 5200, 1);
    w.u32(actors[0], 5201, 1);
    w.string(actors[0], 5216, "OWNER");
    let actions = w.structs(actors[0], 5206, 2);
    for (act, at, strref, no_vo) in [(actions[0], 0.5, 10, 0_u8), (actions[1], 1.5, 12, 1)] {
        w.u8(act, 5300, ActionKind::SpeakLine as u8);
        w.f32(act, 5301, at);
        w.f32(act, 5302, at + 0.75);
        w.u32(act, 22, strref);
        w.string(act, 5563, "voice");
        w.u8(act, 5565, no_vo);
    }

    // DLG line has `no_vo_in_game = Some(1)`, yet action 0 (field 5565 = 0) must still speak.
    let mut s = Stage::new(vec![cut_line(None)], Some(w.save()));
    let mut speaks = s.app.world().resource::<Messages<Speak>>().get_cursor_current();
    // A message lives two frames, so the asks are counted after each frame.
    let mut conversation_speaks = |s: &mut Stage, frames: usize| {
        let mut count = 0;
        for _ in 0..frames {
            s.tick(1);
            count += speaks
                .read(s.app.world().resource::<Messages<Speak>>())
                .filter(|m| m.slot.is_line_cut())
                .count();
        }
        count
    };
    let first_speaks = conversation_speaks(&mut s, 10);
    assert_eq!(s.mode().npc_text(), (10, None));
    assert!(
        s.mode().has_voice(),
        "DLG NoVOIngame must not silence ActionSpeakLine with field 5565 == 0"
    );
    assert_eq!(first_speaks, 1);

    // Action 1 has field 5565 = 1, so it must NOT emit a voice.
    let second_speaks = conversation_speaks(&mut s, 10);
    assert_eq!(s.mode().npc_text(), (12, None));
    assert!(!s.mode().has_voice());
    assert_eq!(second_speaks, 0);
}

/// `GameModeDialog::HandleMessage_SkipDialogMessage` (0x0068DC10) takes a lone empty continue synchronously and
/// releases the skipped line cut before `update` can step it an extra frame, without double-skipping the next line
/// on the same frame.
#[test]
fn skipping_line_cut_with_lone_continue_releases_cut_before_update_and_does_not_double_skip() {
    let mut w = Writer::new("CUT", "V0.1");
    let action = w.add_template(
        "ACTN",
        &[
            Field::scalar(5300, Type::U8),
            Field::scalar(5301, Type::F32),
            Field::scalar(5302, Type::F32),
            Field::scalar(22, Type::TlkString),
            Field::scalar(5563, Type::String),
        ],
    );
    let actor = w.add_template(
        "ACTR",
        &[
            Field::scalar(5201, Type::U32),
            Field::scalar(5216, Type::String),
            Field::of_struct(5206, action, LIST),
        ],
    );
    let root = w.root(
        "CUT",
        &[
            Field::scalar(5000, Type::F32),
            Field::scalar(5018, Type::U8),
            Field::of_struct(5200, actor, LIST),
        ],
    );
    w.f32(root, 5000, 5.0);
    w.u8(root, 5018, 0);
    let actors = w.structs(root, 5200, 1);
    w.u32(actors[0], 5201, 1);
    w.string(actors[0], 5216, "OWNER");
    // Scheduled at 1.05 s (inside the [1.0, 1.1] step if `update` ran on the skip frame): must never fire.
    let actions = w.structs(actors[0], 5206, 1);
    w.u8(actions[0], 5300, ActionKind::SpeakLine as u8);
    w.f32(actions[0], 5301, 1.05);
    w.f32(actions[0], 5302, 2.0);
    w.u32(actions[0], 22, 99);
    w.string(actions[0], 5563, "voice");

    let mut s = Stage::new(
        vec![
            cut_line(Some(1)),
            line(Kind::Player, u32::MAX, Some(2)),
            line(Kind::Npc, 22, Some(3)),
            line(Kind::Player, 30, None),
        ],
        Some(w.save()),
    );
    // 2 warm-up frames + 10 frames of 0.1 s = 1.0 s (just before the 1.05 s SpeakLine).
    s.tick(12);
    assert_eq!(s.mode().shown_line(), Some(0));
    let t = s.playing().player.time();
    assert!(
        t < 1.05 && t + 0.1 >= 1.05,
        "cut clock at {t} should straddle 1.05 on next step"
    );
    let mut speaks = s.app.world().resource::<Messages<Speak>>().get_cursor_current();
    s.press(KeyMessage::SkipDialog);

    // Line cut released synchronously before `update` ran: t = 1.05 s SpeakLine never fired!
    assert!(s.app.world().resource::<Cutscenes>().playing.is_none());
    let late_cut_speaks = speaks
        .read(s.app.world().resource::<Messages<Speak>>())
        .filter(|m| m.slot.is_line_cut() || m.slot == VoiceSlot::Conversation)
        .count();
    assert_eq!(late_cut_speaks, 0, "skipped line cut must not step an extra frame");
    // Advanced to line 2 (ordinary NPC line) and NOT double-skipped on the same frame.
    assert!(s.mode().is_playing());
    assert_eq!(s.mode().shown_line(), Some(2));
    assert_eq!(s.mode().npc_text(), (22, Some("Line 22.")));
}

/// `GameModeDialog::Update` (0x0068DDD0) uses the unscaled frame delta (`Time<Frame>`), not `Time<Virtual>`, so
/// dialogue `lineTimer`, `inputLockout`, and voice duration tracking advance even when `Time<Virtual>` is frozen.
#[test]
fn dialogue_timers_advance_on_frame_clock_when_virtual_time_is_frozen() {
    let mut npc = line(Kind::Npc, 11, Some(1));
    npc.no_vo_in_game = Some(0);
    let mut s = Stage::new(vec![npc, line(Kind::Player, 20, None)], None);
    let dt = Duration::from_millis(100);
    let step_frame_only = |s: &mut Stage, frames: usize| {
        for _ in 0..frames {
            s.app
                .world_mut()
                .resource_mut::<Time<crate::frame::Frame>>()
                .advance_by(dt);
            s.app.update();
        }
    };
    // Start voice with virtual time stuck at 0.0: voice_began timestamps on Time<Frame>.
    step_frame_only(&mut s, 2);
    assert_eq!(s.app.world().resource::<Time>().elapsed_secs(), 0.0);
    assert!(s.mode().voice_speaking(0.2));
    assert!(!s.mode().offered());
    // Advance 5.5 s on Time<Frame> alone (clip is 5.0 s): voice expires and replies are offered.
    step_frame_only(&mut s, 55);
    assert_eq!(s.app.world().resource::<Time>().elapsed_secs(), 0.0);
    assert!(
        s.mode().offered(),
        "replies must offer on Time<Frame> even if Time<Virtual> is frozen"
    );
    // Selecting a reply also succeeds (inputLockout advanced on Time<Frame>).
    s.app.world_mut().resource_mut::<Press>().0 = Some(KeyMessage::SelectResponse(0));
    step_frame_only(&mut s, 1);
    assert!(!s.mode().is_playing());
}
