//! The cutscene's picture: the subtitle and letterbox, its camera, the render state, the frame effects, the fog.

use crate::conversation::cutscene::Cutscenes;
use crate::vector::ToCore;
use bevy::prelude::*;
use paragon_core::conversation::cutscene as rules;
use paragon_core::conversation::cutscene::letterbox;
use paragon_plugin::gui::SharedTree;

/// The fog the cut has on the atmosphere (the latest SetFog's, none once it is gone), given to the renderer as the call
/// it is in the exe: `ActionSetFog::Update` calls `Graphics::SetFogOverride` (0x005389B0) with its record and `Reset`
/// with none. The cut keeps the latest as its own state, so the call is made where that changes.
pub(super) fn set_fog_override(
    cutscenes: Res<Cutscenes>,
    mut sent: Local<Option<crate::render::render_path::FogRecord>>,
    mut out: MessageWriter<crate::render::render_path::SetFogOverride>,
) {
    let now = cutscenes
        .playing
        .as_ref()
        .and_then(|p| p.fog())
        .map(|f| crate::render::render_path::FogRecord {
            colour: crate::render::frame_space::sanitize_fog_rgb(Vec3::from_array(f.color)),
            intensity: f.intensity,
            cap: f.cap,
            zenith: f.zenith,
        });
    if now != *sent {
        *sent = now;
        out.write(crate::render::render_path::SetFogOverride(now));
    }
}

/// The subtitle of a script's cutscene, at the bottom of the screen.
#[derive(Component)]
pub(super) struct Subtitle;

/// The bars over the top and bottom of the screen while a script's cutscene or a conversation
/// plays, over the HUD: cutscene.gfx's and conversation.gfx's two black bars, sized to crop the
/// picture to 16:9 (none at 16:9, 5% each at 16:10, 12.5% at 4:3: lib-agent-2, 2026-10-18).
#[derive(Component)]
pub(super) struct Letterbox;

pub(super) fn setup_subtitle(mut commands: Commands) {
    for top in [true, false] {
        commands.spawn((
            Letterbox,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                top: if top { Val::Px(0.0) } else { Val::Auto },
                bottom: if top { Val::Auto } else { Val::Px(0.0) },
                height: Val::Percent(letterbox(16.0 / 10.0)),
                ..default()
            },
            BackgroundColor(Color::BLACK),
            GlobalZIndex(10),
            Visibility::Hidden,
        ));
    }
    commands.spawn((
        Subtitle,
        GlobalZIndex(11),
        Text::new(""),
        // The cutscene screen's subtitle: top centre, gold (#cfbe5f), its size 16 at the movie's
        // scale, taken here as 22 px.
        TextFont {
            font_size: bevy::text::FontSize::Px(22.0),
            ..default()
        },
        TextColor(Color::srgb_u8(0xcf, 0xbe, 0x5f)),
        TextShadow::default(),
        TextLayout::justify(Justify::Center),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Percent(10.0),
            right: Val::Percent(10.0),
            top: Val::Percent(2.0),
            ..default()
        },
    ));
}

/// The fallback script cutscene subtitle (`Cutscene.SubtitleText`), filtered by the player's subtitle setting,
/// with talk table markup handled by `plain_line`. Some(None) where the text did not change ([`show_subtitle`]
/// puts it on screen); none where the app has no rules' world.
pub(super) fn subtitle_text(
    world: &World,
    state: Option<Res<paragon_core::conversation::state::ConversationState>>,
    cutscenes: Res<Cutscenes>,
    talks: Option<Res<crate::conversation::dialogue::talks::Talks>>,
    real: Option<Res<crate::conversation::dialogue::RealConversation>>,
    install: Res<crate::world::level::Install>,
    tree: Option<Res<SharedTree>>,
    mut start_level: Local<Option<i32>>,
    mut shown: Local<Option<(Option<u32>, Option<String>)>>,
    mut tags: Local<Vec<(String, String)>>,
) -> Option<Option<String>> {
    let state = state?;
    let script = cutscenes.playing.as_ref().filter(|p| p.line.is_none());
    let wanted = script.filter(|_| real.is_none()).and_then(|_| {
        let level = tree.and_then(|tree| {
            let tree = tree.lock();
            tree.options.loaded().then(|| tree.options.subtitles())
        });
        let level = level.unwrap_or_else(|| {
            *start_level.get_or_insert_with(|| {
                crate::ui::options::load_from(crate::settings::Settings::in_world(world).options_file.as_deref())
                    .subtitles()
            })
        });
        let sub = state.cutscene_mode.subtitle();
        let id = sub.shown(level);
        let inline = sub.shown_inline(level).map(str::to_owned);
        (id.is_some() || inline.is_some()).then_some((id, inline))
    });
    if *shown == wanted {
        return Some(None);
    }
    *shown = wanted.clone();
    if tags.is_empty() {
        *tags = crate::conversation::dialogue::talks::dialog_tags(&install.0);
    }
    Some(Some(
        wanted
            .and_then(|(id, inline)| inline.or_else(|| id.and_then(|id| talks.as_ref().and_then(|t| t.string(id)))))
            .map_or_default(|line| {
                paragon_core::conversation::text::plain_line(&tags, paragon_core::world::World::from_ecs(world), &line)
            }),
    ))
}

/// A script's cutscene's subtitle: the line spoken last ([`subtitle_text`]), until the next or the end; its bars while
/// it plays.
pub(super) fn show_subtitle(
    In(subtitle): In<Option<Option<String>>>,
    cutscenes: Res<Cutscenes>,
    dialogue: Res<crate::conversation::dialogue::open_conversation::Dialogue>,
    windows: Query<&Window>,
    mut text: Query<&mut Text, With<Subtitle>>,
    mut bars: Query<(&mut Visibility, &mut Node), With<Letterbox>>,
    real: Option<Res<crate::conversation::dialogue::RealConversation>>,
) {
    let Some(subtitle) = subtitle else { return };
    // The conversation movie draws the bars and the subtitle itself (it reads `Cutscene.SubtitleText`).
    let barred = if real.is_none() && (cutscenes.playing.is_some() || dialogue.is_playing()) {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    let height = Val::Percent(letterbox(
        windows
            .iter()
            .next()
            .map_or(16.0 / 9.0, |w| w.width() / w.height().max(1.0)),
    ));
    for (mut bar, mut node) in &mut bars {
        if *bar != barred {
            *bar = barred;
        }
        if node.height != height {
            node.height = height;
        }
    }
    let Some(line) = subtitle else { return };
    let Ok(mut text) = text.single_mut() else { return };
    text.0 = line;
}

/// The cut's camera on the rig: its place, its orientation (a camera looking along its +y with +z up, as the rig's) and
/// its field of view, the cut's over the camera's aspect (render/pillarbox.rs) as the vertical one, unsmoothed, as
/// `CameraRig::UpdateCutsceneCamera` (0x006C27B0) writes the player's view. The camera and field of view it found are
/// given back at once after (0x00692450, DAOLib dev/CAMERA.md; camera/rig.rs). It writes the rig when the cut drives
/// the camera.
pub(super) fn drive_camera(
    transforms: bevy::transform::helper::TransformHelper,
    mut cutscenes: ResMut<Cutscenes>,
    pillarbox: Res<crate::render::pillarbox::Pillarbox>,
    driver: Res<crate::camera::CameraDriver>,
    mut game: ResMut<crate::camera::GameCamera>,
) {
    let Some(playing) = cutscenes.bypass_change_detection().playing.as_mut() else {
        return;
    };
    let Some((eye, turn, fov)) = &mut playing.camera else {
        return;
    };
    // CutscenePlayer::Step (0x007DD4C0) reads the camera model after AttachToObjectNode.
    // Resolve the attachment before propagation so the rig, lights and listener share the
    // same world pose. The actor's own track remains local to the attachment.
    if !playing.links.is_empty()
        && let Some(id) = playing.camera_id
        && let Some(at) = playing.cut.actors.iter().position(|a| a.id == id)
        && let Some(entity) = playing.actors[at].entity
        && playing.links.contains_key(&entity)
        && let Some(model) = crate::transforms::world_transform(&transforms, entity)
    {
        *eye = crate::coords::to_game(model.translation());
        *turn = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2) * model.rotation();
    }
    if *driver != crate::camera::CameraDriver::Cut {
        return;
    }
    // No window with a size yet: nothing is drawn, and the camera has no aspect to divide by.
    let Some(aspect) = pillarbox.aspect() else { return };
    let (eye, turn, fov) = rules::player::get_camera_view((eye.core(), turn.core(), *fov), aspect);
    game.show(eye, turn, fov);
}

/// What a cut's load and teardown put in the renderer's globals. `CutscenePlayer::Load` (0x007E1910) keeps the shadow
/// range override (0x00BF2094) for the player and, from `CutsceneShadowRadius` (field 5020, 0x139C), squares a range
/// above 0 into it (0x007E21A0), and stores `CutsceneEnableLevelFBEs` (field 5013, 0x1395) in the area's frame effects'
/// switch (0x007E214E); the cut player's teardown (`CutscenePlayer::Teardown` 0x007E10A0) puts the override back
/// (0x007E17D1) and the switch to 1 (0x007E17C4). A cut replaced is torn down before the next one's load. `kept` holds
/// the override the cut now loaded kept.
pub(super) fn drive_render_state(
    mut cutscenes: ResMut<Cutscenes>,
    mut reach: ResMut<crate::render::shadow::Reach>,
    mut effects: ResMut<paragon_core::rendering::frame_effects::FrameEffects>,
    mut lights: Option<ResMut<crate::world::level::lights::LevelLights>>,
    mut kept: Local<Option<f32>>,
) {
    let new = cutscenes.playing.as_ref().is_some_and(|p| p.player.render_pending());
    if (cutscenes.playing.is_none() || new)
        && let Some(old) = kept.take()
    {
        reach.0.end_cut(old);
        effects.set_level_effects(true);
        // The teardown sets the light-subset switch back on (0x007E1752) and changes the light layout
        // (`CutscenePlayer::Teardown`, CALL 0x00461F60 at 0x007E1759).
        if let Some(lights) = lights.as_mut() {
            lights.scene.manager.end_cut();
        }
    }
    if new && let Some(playing) = cutscenes.playing.as_mut() {
        *kept = playing.player.apply_render_load(&mut reach.0, &mut effects);
        // The cut's start of play sets the light-subset switch to its CutsceneLightOcclusion (0x007E4294, the player's
        // +0x28 from field 5021, `CutscenePlayer::Load` 0x007E21DC) and changes the light layout
        // (`CutscenePlayer::Update`, CALL 0x00461F60 at 0x007E429C).
        if let Some(lights) = lights.as_mut() {
            lights.scene.manager.begin_cut(playing.cut.light_occlusion);
        }
    }
}

/// The frame effects a cut or a conversation runs (core's rules): a cut's actions while it plays, a line cut included
/// (`update_cut_actions`); the dialogue's own da_dof listed on a conversation's line with no cut and out otherwise
/// (`list_dialogue_dof`, `ShowLine` 0x0068E250).
pub(super) fn drive_frame_effects(
    cutscenes: Res<Cutscenes>,
    dialogue: Res<crate::conversation::dialogue::open_conversation::Dialogue>,
    install: Res<crate::world::level::Install>,
    mut effects: ResMut<paragon_core::rendering::frame_effects::FrameEffects>,
) {
    let playing = cutscenes.playing.as_ref();
    let mut files = crate::render::frame::InstallFiles(&install.0);
    effects.update_cut_actions(playing.map_or(&[], |p| p.frame_effects.as_slice()), &mut files);
    effects.list_dialogue_dof(
        playing.is_none() && dialogue.is_playing() && dialogue.mode.stages_line() && !dialogue.mode.plays_cut(),
    );
}

#[cfg(test)]
mod tests {
    use crate::conversation::cutscene::tests_support::{blank_cut, fog_cut, play};
    use paragon_formats::cutscene::Cutscene;

    use super::*;

    #[test]
    fn fallback_subtitles_follow_the_option_and_keep_unvoiced_lines() {
        use crate::conversation::dialogue::{open_conversation::Dialogue, talks::Talks};
        use crate::world::level::Install;
        use paragon_core::conversation::state::ConversationState;
        use paragon_core::gui::panels::options::Options;

        const LINE: u32 = 34700;
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let talks = Talks::new(install.clone());
        let tree = SharedTree::default();
        tree.lock().options = Options::from_texts(Some("[GameOptions]\nSubtitlesLevel=1\n"), None);

        let mut app = App::new();
        paragon_core::world::World::default().move_into(app.world_mut());
        app.insert_resource(tree.clone())
            .insert_resource(Install(install))
            .insert_resource(talks)
            .init_resource::<Dialogue>()
            .init_resource::<Cutscenes>()
            .add_systems(Startup, setup_subtitle)
            .add_systems(Update, subtitle_text.pipe(show_subtitle));
        app.world_mut().resource_mut::<Cutscenes>().playing = Some(play(blank_cut()));

        let set_line = |app: &mut App, voiced| {
            app.world_mut()
                .resource_mut::<ConversationState>()
                .cutscene_mode
                .subtitle_mut()
                .set(Some(LINE), voiced);
        };
        let shown = |app: &mut App| {
            app.update();
            let world = app.world_mut();
            world
                .query_filtered::<&Text, With<Subtitle>>()
                .single(world)
                .unwrap()
                .0
                .clone()
        };

        set_line(&mut app, true);
        let line = shown(&mut app);
        assert!(!line.is_empty(), "voiced text is shown at level 1");
        tree.lock().options.set("GameOptions.SubtitlesLevel", "0");
        assert_eq!(shown(&mut app), "", "level 0 clears the displayed voiced line");
        set_line(&mut app, false);
        assert_eq!(shown(&mut app), line, "unvoiced text is shown at level 0");
    }

    /// A script world with an area's list current, empty.
    fn area_current() -> paragon_core::world::World {
        struct NoFiles;
        impl paragon_core::rendering::frame_effects::effect_file::EffectFiles for NoFiles {
            fn load_effect_file(
                &mut self,
                _: &str,
                _: &mut paragon_core::rendering::frame_target::SharedTargets,
            ) -> Option<std::sync::Arc<paragon_core::rendering::frame_effects::effect_file::Program>> {
                None
            }
        }
        let mut world = paragon_core::world::World::default();
        world
            .frame_effects_mut()
            .load_area("area", std::iter::empty(), None, &mut NoFiles);
        world.frame_effects_mut().set_scene_active("area");
        world
    }

    /// `CutscenePlayer::Load` (0x007E219C: the range squared into the override; 0x007E2117: the level frame effects'
    /// byte stored) and the teardown (the override back, the byte a 1) as a cut starts and ends, each a light layout
    /// change (0x007E429C, 0x007E1759).
    #[test]
    fn a_cuts_load_and_teardown_set_the_shadow_range_and_the_level_effects() {
        /// Fixture: a cut's CutsceneShadowRadius.
        const RANGE: f32 = 12.0;
        let mut app = App::new();
        area_current().move_into(app.world_mut());
        app.init_resource::<Cutscenes>()
            .init_resource::<crate::render::shadow::Reach>()
            .insert_resource(crate::world::level::lights::LevelLights::of_fills(Vec::new(), 3))
            .add_systems(Update, drive_render_state);
        let layout = |app: &App| {
            let lights = app.world().resource::<crate::world::level::lights::LevelLights>();
            lights.scene.manager.layout_stamp()
        };
        let occlusion = |app: &App| {
            let lights = app.world().resource::<crate::world::level::lights::LevelLights>();
            lights.scene.manager.light_occlusion()
        };
        let mut stamp = layout(&app);
        let cut = Cutscene {
            shadow_radius: RANGE,
            enable_level_fbes: false,
            ..blank_cut()
        };
        app.world_mut().resource_mut::<Cutscenes>().playing = Some(play(cut));
        app.update();
        stamp += 1;
        assert_eq!(layout(&app), stamp, "the cut's start of play changes the light layout");
        assert!(
            !occlusion(&app),
            "the cut's CutsceneLightOcclusion, false here, turns the subset switch off (0x007E4294)"
        );
        let mut loaded = paragon_core::rendering::shadow_maps::ShadowReach::default();
        loaded.begin_cut(RANGE);
        assert_eq!(app.world().resource::<crate::render::shadow::Reach>().0, loaded);
        assert!(
            !app.world()
                .resource::<paragon_core::rendering::frame_effects::FrameEffects>()
                .level_effects_on()
        );
        app.update();
        assert_eq!(layout(&app), stamp, "a later frame does not reapply the load");
        // A replacement without an empty frame restores the original override before the new load.
        app.world_mut().resource_mut::<Cutscenes>().playing = Some(play(Cutscene {
            shadow_radius: 0.0,
            enable_level_fbes: true,
            ..blank_cut()
        }));
        app.update();
        stamp += 2;
        assert_eq!(layout(&app), stamp);
        assert_eq!(
            app.world().resource::<crate::render::shadow::Reach>().0,
            paragon_core::rendering::shadow_maps::ShadowReach::default()
        );
        assert!(
            app.world()
                .resource::<paragon_core::rendering::frame_effects::FrameEffects>()
                .level_effects_on()
        );
        app.world_mut().resource_mut::<Cutscenes>().playing = None;
        app.update();
        stamp += 1;
        assert_eq!(layout(&app), stamp, "the teardown changes it again");
        assert!(occlusion(&app), "the teardown turns the switch back on (0x007E1752)");
        assert_eq!(
            app.world().resource::<crate::render::shadow::Reach>().0,
            paragon_core::rendering::shadow_maps::ShadowReach::default()
        );
        assert!(
            app.world()
                .resource::<paragon_core::rendering::frame_effects::FrameEffects>()
                .level_effects_on()
        );
    }

    /// `ActionSetFog::Reset` (0x007CD3F0), run at the teardown by `Actor::Reset` (slot +0x8, 0x007D8A91): the fog
    /// override a SetFog put on the atmosphere is cleared (`SetFogOverride` with null, 0x005389B0), so the area's own
    /// fog shows again.
    #[test]
    fn set_fog_reset_clears_the_override_as_the_cut_is_let_go() {
        use crate::render::render_path::SetFogOverride;
        let mut app = App::new();
        app.add_message::<SetFogOverride>()
            .init_resource::<Cutscenes>()
            .add_systems(Update, set_fog_override);
        let mut playing = play(fog_cut());
        playing.run_to(1.0);
        app.world_mut().resource_mut::<Cutscenes>().playing = Some(playing);
        let sent = |app: &mut App| -> Vec<Option<f32>> {
            app.world_mut()
                .resource_mut::<Messages<SetFogOverride>>()
                .drain()
                .map(|SetFogOverride(f)| f.map(|f| f.intensity))
                .collect()
        };
        app.update();
        assert_eq!(sent(&mut app), vec![Some(0.5)], "the SetFog's Update puts its fog on");
        app.world_mut().resource_mut::<Cutscenes>().playing = None;
        app.update();
        assert_eq!(sent(&mut app), vec![None], "the teardown's Reset clears it");
        app.update();
        assert_eq!(
            sent(&mut app),
            Vec::<Option<f32>>::new(),
            "cleared once, nothing more to clear"
        );
    }

    /// `GameModeDialog::ShowLine` (0x0068E250) skips staging and `da_dof` for slideshows (`forced == true`,
    /// `stages_line() == false`), enabling `da_dof` only for staged ordinary dialogue lines.
    #[test]
    fn drive_frame_effects_disables_dialogue_dof_for_slideshows() {
        use paragon_core::conversation::{
            Files, ambient::AmbientDialogs, file::ConversationFile, file::FileLine, walk::Talk,
        };
        use paragon_core::gui::ConversationRequest;
        use paragon_core::rendering::frame_effects::FrameEffects;
        use paragon_core::rendering::frame_effects::effect_file::{EffectFiles, Program};
        use paragon_core::rendering::frame_target::SharedTargets;
        use paragon_core::world::state::object::ObjectType;
        use std::sync::Arc;

        struct DofFile;
        impl EffectFiles for DofFile {
            fn load_effect_file(&mut self, name: &str, _: &mut SharedTargets) -> Option<Arc<Program>> {
                Some(Arc::new(Program {
                    id: name.to_owned(),
                    ..Default::default()
                }))
            }
        }

        struct OneFile(Arc<ConversationFile>);
        impl Files for OneFile {
            fn open(&self, _: &str) -> Option<Arc<ConversationFile>> {
                Some(Arc::clone(&self.0))
            }
            fn text_empty(&self, id: u32) -> bool {
                id == u32::MAX
            }
        }

        struct NoScripts;
        impl paragon_core::conversation::Scripts for NoScripts {
            fn run(&mut self, _: &mut paragon_core::world::World, _: &str, _: u32) -> Result<Option<i32>, String> {
                Ok(None)
            }
            fn release_look_at(
                &mut self,
                _: &mut paragon_core::world::World,
                _: u32,
            ) -> Option<paragon_core::conversation::scene_objects::ReleaseShown> {
                None
            }
            fn with_game(
                &mut self,
                _: &mut paragon_core::world::World,
                _: &mut dyn FnMut(&mut paragon_core::game::Game<'_>),
            ) {
            }
        }

        let install = crate::test_support::empty_install();
        let files = OneFile(Arc::new(ConversationFile {
            name: "slide".into(),
            starts: vec![0],
            lines: vec![Some(FileLine {
                text: 7,
                inline_text: Some("Slide.".into()),
                no_vo_in_game: true,
                ..Default::default()
            })],
            ..Default::default()
        }));

        for forced in [false, true] {
            let mut world = paragon_core::world::World::default();
            let area = world.add(ObjectType::Area, "a", "a", world.module(), Default::default());
            let hero = world.hero();
            world.put_in_area(hero, area);
            let owner = world.add(ObjectType::Creature, "o", "o", area, Default::default());
            let mut dialogue = crate::conversation::dialogue::open_conversation::Dialogue::default();
            let mut barks = AmbientDialogs::default();
            let mut scripts = NoScripts;
            let mut talk = Talk {
                world: &mut world,
                scripts: &mut scripts,
                files: &files,
            };
            let request = ConversationRequest {
                owner,
                other: hero,
                file: "slide".into(),
                forced,
                ..Default::default()
            };
            assert!(dialogue.mode.accept(&mut talk, &mut barks, request, None));
            dialogue.mode.enter(&mut talk, &mut barks);

            let mut effects = FrameEffects::default();
            effects.make_dialogue_dof(&[], &mut DofFile);

            let mut app = App::new();
            app.insert_resource(crate::world::level::Install(Arc::clone(&install)))
                .insert_resource(dialogue)
                .insert_resource(effects)
                .init_resource::<Cutscenes>()
                .add_systems(Update, drive_frame_effects);
            app.update();
            let listed = app.world().resource::<FrameEffects>().screen_effect("da_dof").is_some();
            assert_eq!(listed, !forced, "forced = {forced}");
        }
    }
}
