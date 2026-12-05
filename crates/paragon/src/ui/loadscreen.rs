//! The loading screen (issue #87): while an area is built the engine shows a screen over the world, and shows the world
//! when the area is ready to draw. Paragon showed the area half-built: flat fog colour while pipelines and textures arrived.
//!
//! What the engine does (DAOLib dev/GUI.md "Loading screen choice", dev/LOAD_EVENTS.md; lib-agent-2): `GameModeLoading`
//! (0x006C63F0) shows a scene by the loading kind: 2 (a saved game) and 8 (a new game) Loading 0x0E, the `load_town`
//! movie; 3 Saving; 4 and 5 Loading or LightLoading unless the world map is usable; 7 (`DoAreaTransition`) only the world
//! map when its scene is up, else no `SetScreen`. The scene's bit 1 switches world rendering off while it is shown. The
//! movie's text is `GUILoading.LoadingText`, which `SetLoadHint` (script command 322) gives from a 2DA's `StrRef` column
//! (0x00660EE0, table 206 `loadhints` by default). On leaving, the engine plays the movie's `Outro`, and the scene is closed
//! when the movie sets `_root.WaitingToBeStopped` (0x0051AE72).
//!
//! What is here: the screen is up from the frame the load mode (9) begins, from a save or a transition, or the module's
//! first area of a new game, and is taken down when the engine's load mode is over and the area is ready to draw: the
//! level and its meshes are there and the render world has no pipeline still compiling for a few frames in a row. The world
//! keeps rendering behind an opaque black node (bit 1 reads "rendering off"; it must render for its pipelines to compile).
//! With the `gui` feature the node has the game's movie over it (gui.rs), without it the frame is plain black.
//!
//! Which scene (lib-agent-2, 2026-10-19, `%TEMP%\lib-agent-2-loadscr.md`): a transition's own request (kind 7) shows nothing;
//! its first state finds the area and shows LightLoading 0x21 when the area is in the list in memory (state 5), Loading
//! 0x0E when another list is swapped in (state 4); a saved game (kind 2) and a new game (kind 8) show Loading. Only Loading
//! shows the hint. CustomLoading and the fade screen are never chosen, and SetLoadImage is a stub.
//!
//! Stand-ins: the Saving screen is not made; the list in memory is the current area's list (the
//! engine keeps a list it fast-loaded as well, which is not modelled).

use crate::scripting::rules;
use crate::world::level::{LevelRoot, module_events::ModuleLoaded};
use bevy::ecs::system::SystemState;
use bevy::prelude::*;
use bevy::render::render_resource::PipelineCache;
use bevy::render::{Render, RenderApp, RenderSystems};
use paragon_core::gui::GameMode;
use paragon_core::gui::scenes::SceneLeave;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Paragon's own gates, not the exe's: the exe has no time or frame count here. `GameModeLoading::SetLoadKind` (0x006C63F0,
/// decompiled) only chooses the scene and begins the load's state machine; the screen leaves when that is done (the
/// `!loading` test below, the engine's own condition) and the movie plays its Outro. What these two add is for this port's
/// pipeline compiles, which run in the background after the load is done (Bevy compiles pipelines on its own threads): the
/// most time the screen stays, in seconds (a load that never settles is shown anyway), and the frames in a row with nothing
/// compiling before the area counts as ready to draw.
const SHOWN_MOST: f32 = 40.0;
const CALM_FRAMES: u32 = 10;

/// Which scene: Loading 0x0E (the `load_town` movie, with the hint), LightLoading 0x21 (`load_light`, the word alone), or the
/// world map 0x10, which a load shows in their place when the map is usable (0x006C6060, read in the GOG exe: its scene is up
/// and a travel is under way, `WorldMap` +0xA8 non-zero); it has no outro and is hidden when the load is over (gui_map.rs's
/// `travel`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Town,
    Light,
    WorldMap,
}

impl Kind {
    /// The scene's `b`, as its constructor gives it to `GUIScene`: Loading 5 (`GUILoading` 0x007289F0), LightLoading 1
    /// (`GUILightLoading` 0x007280B0), the world map 8 (`GUIWorldMap` 0x0072ECE0).
    pub fn b(self) -> u8 {
        use paragon_core::gui::scenes::{SCENE_B_BOOK, SCENE_B_OUTRO, SCENE_B_WORLD_OFF};
        match self {
            Self::Town => SCENE_B_WORLD_OFF | SCENE_B_OUTRO,
            Self::Light => SCENE_B_WORLD_OFF,
            Self::WorldMap => SCENE_B_BOOK,
        }
    }
}

/// What the screen is doing. gui.rs reads it to show the movie and writes `closed` when the movie's outro has ended.
#[derive(Resource, Default)]
pub struct LoadScreen {
    /// The scene is shown: the backdrop, and the movie if one is played.
    pub up: bool,
    /// The scene shown now, and the one the next load shows (a transition says; a save load or a new game is Loading).
    pub kind: Kind,
    pub next: Kind,
    /// `GUILoading.LoadingText`.
    pub text: String,
    /// The area is ready: the movie plays its Outro, and the scene closes when it has ended.
    pub outro: bool,
    /// The movie's outro has ended (it set `_root.WaitingToBeStopped`).
    pub closed: bool,
    /// A movie is played over the backdrop (the `gui` feature, with `load_town` among the movies).
    pub movie: bool,
    /// The world map's movie is up (gui.rs says): a load begun under it shows it.
    pub world_map: bool,
    /// The movies are drawn over the game's frame (gui.rs, #179), which is black under them while the world is not drawn:
    /// the backdrop node, which would lie over them, is not shown.
    pub over_frame: bool,
    since: Option<std::time::Instant>,
    calm: u32,
    pending: bool,
    /// The text of the last `SetLoadHint`: the scene's attribute lives on after it (0x00652730).
    hint: String,
}

/// Pipelines still compiling in the render world, as it counted them last frame.
#[derive(Resource, Clone, Default)]
struct Compiling(Arc<AtomicUsize>);

#[derive(Component)]
struct Backdrop;

pub struct LoadScreenPlugin;

impl Plugin for LoadScreenPlugin {
    fn build(&self, app: &mut App) {
        let compiling = Compiling::default();
        app.init_resource::<LoadScreen>()
            .insert_resource(compiling.clone())
            .add_systems(Startup, spawn_backdrop)
            .add_systems(
                Update,
                (run, show_backdrop).chain().in_set(crate::frame::InterfaceUpdateSet),
            );
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render
                .insert_resource(compiling)
                .add_systems(Render, count_compiling.in_set(RenderSystems::Cleanup));
        }
    }
}

fn count_compiling(cache: Res<PipelineCache>, compiling: Res<Compiling>) {
    compiling.0.store(cache.waiting_pipelines().count(), Ordering::Relaxed);
}

fn spawn_backdrop(mut commands: Commands) {
    commands.spawn((
        Backdrop,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        BackgroundColor(Color::BLACK),
        // Over the frame and the placeholders, under the movies (gui.rs puts them from 1000).
        GlobalZIndex(900),
        Visibility::Hidden,
    ));
}

impl LoadScreen {
    /// The world is not drawn: the scene is up, its show switched the drawing off (`GUIScene::OnShow` 0x00A55820, the
    /// world-off bit of its `b`: Loading and LightLoading, not the world map), and it is not yet in its Outro. The world
    /// shows from the Outro's start (the scene's Hide gives world rendering back first, 0x00A55910), the movie fading over it.
    pub fn world_hidden(&self) -> bool {
        self.up && paragon_core::gui::scenes::gui_scene_on_show(self.kind.b()).world_off && !(self.outro && self.movie)
    }

    /// The screen is up, through its Outro until the scene is down, or a load has begun that puts it up next frame.
    pub fn shown(&self) -> bool {
        self.up || self.pending
    }
}

/// The engine's load mode (9) is under way for a load, not a save: a save's loading mode (kind 3) shows the Saving
/// scene, not this one (saving.rs).
pub fn load_mode(state: &paragon_core::world::WorldState) -> bool {
    state.game_mode_controller.mode() == GameMode::Loading && state.interface.loading_kind != 3
}

fn show_backdrop(screen: Res<LoadScreen>, mut backdrop: Query<&mut Visibility, With<Backdrop>>) {
    let want = if screen.world_hidden() && !screen.over_frame {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut v in &mut backdrop {
        if *v != want {
            *v = want;
        }
    }
}

/// What the load screen's frame reads and keeps of the app.
#[derive(bevy::ecs::system::SystemParam)]
struct RunFrame<'w, 's> {
    screen: ResMut<'w, LoadScreen>,
    talks: Res<'w, crate::conversation::dialogue::talks::Talks>,
    module: Res<'w, ModuleLoaded>,
    compiling: Res<'w, Compiling>,
    roots: Query<'w, 's, (), With<LevelRoot>>,
    meshes: Query<'w, 's, (), With<Mesh3d>>,
    last_mode: Local<'s, GameMode>,
    last_sent: Local<'s, bool>,
}

/// What [`run`] reads of the rules before it changes the screen.
struct RulesSeen {
    mode: GameMode,
    loading: bool,
    loaded_from_save: bool,
    load_hint: Option<u32>,
    world_map_asked: bool,
    travel_state: u8,
}

/// What [`run`] tells the rules after it changed the screen: the hint taken, the world map's load screen as it was told,
/// and whether the screen came down after.
struct RulesTold {
    hint_taken: bool,
    world_map_load_screen: bool,
    down: bool,
}

/// The load screen's frame. The load's kind chooses the world map as its screen where `SetLoadKind` (0x006C63F0) calls
/// `UseWorldMapAsScreen`: CALLs 0x006C647A, 0x006C64AC and 0x006C64CF. Exclusive: the world map's load screen is told
/// through the rules' world (`set_world_map_load_screen`); the rules are read first, the screen changed, then the rules
/// told, in the order the frame made them.
fn run(world: &mut World, frame: &mut SystemState<RunFrame>) {
    if !rules::has_rules(world) {
        return;
    }
    let seen = {
        let script = rules::rules(world);
        RulesSeen {
            mode: script.game_mode_controller.mode(),
            loading: load_mode(script),
            loaded_from_save: script.save_marks.loaded_from_save(),
            load_hint: script.interface.load_hint,
            world_map_asked: script.interface.loading_world_map_asked,
            travel_state: script.world_map.travel_state().number(),
        }
    };
    let Ok(frame) = frame.get_mut(world) else {
        return;
    };
    let told = run_screen(frame, &seen);
    if told.hint_taken {
        rules::rules_mut(world).interface.load_hint = None;
    }
    // Load step 7 waits on the world map's movie only while the load's screen is the world map (+0x14C == 0x10) and its scene is
    // up (GUIWorldMap +0xBC; 0x006C91F2, 0x006C9206): the script world holds POSTLOADEXIT under the same two tests. Told every
    // frame, nearly always the same: the hold is read by the load's step, never by change detection, so the world is not
    // marked changed for it.
    rules::with_rules_unmarked(world, |script| {
        script.set_world_map_load_screen(told.world_map_load_screen);
    });
    if told.down {
        rules::rules_mut(world).set_world_map_load_screen(false);
    }
}

/// [`run`]'s changes of the screen, from what the rules held at the frame's start.
fn run_screen(frame: RunFrame, seen: &RulesSeen) -> RulesTold {
    let RunFrame {
        mut screen,
        talks,
        module,
        compiling,
        roots,
        meshes,
        mut last_mode,
        mut last_sent,
    } = frame;
    let mode = seen.mode;
    let loading = seen.loading;
    let mut hint_taken = false;
    // Begun: the load mode is entered (a saved game, a transition), or the module's first area of a new game is made.
    if (loading && *last_mode != GameMode::Loading) || (module.sent && !*last_sent && !seen.loaded_from_save) {
        screen.pending = true;
    }
    *last_mode = mode;
    *last_sent = module.sent;
    if screen.pending && !screen.up {
        screen.pending = false;
        screen.up = true;
        screen.outro = false;
        screen.closed = false;
        screen.calm = 0;
        screen.since = Some(std::time::Instant::now());
        // SetLoadHint resolved its row when it was called (core); a text the talk table lacks leaves the earlier one. The
        // hint is taken from the rules either way ([`run`]).
        hint_taken = true;
        if let Some(text) = seen.load_hint.and_then(|strref| talks.string(strref)) {
            screen.hint = text;
        }
        // Only the Loading scene shows the hint; a hint a "?" is in is a missing string, which the movie ignores.
        screen.kind = std::mem::take(&mut screen.next);
        // 0x006C6060: the world map's scene up (GUIWorldMap +0xBC, the test at 0x006C6077) and a travel under way (WorldMap +0xA8 non-zero), called by
        // `SetLoadKind` for the kinds 4, 5 and 7 alone (CALLs 0x006C647A, 0x006C64AC, 0x006C64CF); the area load steps' kind
        // that follows leaves the screen they chose (core's `loading_world_map_asked`).
        if paragon_core::gui::system::keeps_world_map_up(seen.world_map_asked, screen.world_map, seen.travel_state) {
            screen.kind = Kind::WorldMap;
        }
        screen.text = if screen.kind == Kind::Town && !screen.hint.contains('?') {
            screen.hint.clone()
        } else {
            String::new()
        };
        info!("load screen: {:?} up (hint {:?})", screen.kind, screen.text);
    }
    let mut told = RulesTold {
        hint_taken,
        world_map_load_screen: screen.up && screen.kind == Kind::WorldMap && screen.world_map,
        down: false,
    };
    if !screen.up {
        return told;
    }
    let shown = screen.since.map_or(0.0, |t| t.elapsed().as_secs_f32());
    if !screen.outro {
        // The engine's own condition (the load mode over) and the draw's: a level with meshes, nothing compiling.
        let ready = !loading && !roots.is_empty() && !meshes.is_empty() && compiling.0.load(Ordering::Relaxed) == 0;
        screen.calm = if ready { screen.calm + 1 } else { 0 };
        if screen.calm >= CALM_FRAMES || shown > SHOWN_MOST {
            screen.outro = true;
            info!("load screen: the area is ready after {shown:.1} s");
        }
    }
    // The scene's close (`GUIScene::Close` 0x00A55910): only a scene whose `b` has the outro bit waits on its movie's Outro;
    // LightLoading and the world map are closed at once.
    let waits = paragon_core::gui::scenes::gui_scene_close(screen.kind.b()).leave == SceneLeave::PlayOutro;
    if screen.outro && (!screen.movie || !waits || screen.closed || shown > SHOWN_MOST + 5.0) {
        screen.up = false;
        screen.outro = false;
        told.down = true;
        info!("load screen: down");
    }
    told
}

#[cfg(test)]
mod tests {
    use super::{Kind, LoadScreen};
    use paragon_core::gui::scenes::{SceneLeave, gui_scene_close};

    /// `GUIScene::Close` (0x00A55910) by the load's scenes' b: Loading (5, `GUILoading` 0x007289F0) plays its Outro and
    /// gives the world back; LightLoading (1, `GUILightLoading` 0x007280B0) gives the world back and is closed at once,
    /// no Outro; the world map (8) is closed at once and never had the world off.
    #[test]
    fn gui_scene_close_0x00a55910_only_the_loading_scene_waits_on_an_outro() {
        let town = gui_scene_close(Kind::Town.b());
        assert_eq!(town.leave, SceneLeave::PlayOutro);
        assert!(town.world_on);
        let light = gui_scene_close(Kind::Light.b());
        assert_eq!(light.leave, SceneLeave::CloseScreen);
        assert!(light.world_on);
        let map = gui_scene_close(Kind::WorldMap.b());
        assert_eq!(map.leave, SceneLeave::CloseScreen);
        assert!(!map.world_on);
        assert!(map.book_back_off);
    }

    /// `GUIScene::OnShow` (0x00A55820) switches the world off only for a scene whose b has bit 1 (0x00A55850): Loading and
    /// LightLoading hide the world while up, the world map serving as the load screen (b 8) leaves it drawn.
    #[test]
    fn gui_scene_on_show_0x00a55820_hides_the_world_only_for_the_world_off_scenes() {
        for (kind, hidden) in [(Kind::Town, true), (Kind::Light, true), (Kind::WorldMap, false)] {
            let screen = LoadScreen {
                up: true,
                kind,
                ..LoadScreen::default()
            };
            assert_eq!(screen.world_hidden(), hidden, "{kind:?}");
        }
        assert!(!LoadScreen::default().world_hidden(), "no scene up");
    }

    /// A scene with the outro bit (4, tested at 0x00A55934) is not dropped by its close: the movie plays its Outro (GUI
    /// system slot 0x144, 0x00A5594F) with the scene still up, the world drawn under it from the Outro's start (the
    /// world-off bit's slot 0x98 runs first, 0x00A55932), and the scene goes only when the movie closes it.
    #[test]
    fn gui_scene_close_0x00a55910_with_outro_keeps_the_scene_up_while_the_outro_plays() {
        let screen = LoadScreen {
            up: true,
            movie: true,
            outro: true,
            ..LoadScreen::default()
        };
        assert!(!screen.world_hidden(), "the world shows from the Outro's start");
        let no_movie = LoadScreen {
            up: true,
            outro: true,
            ..LoadScreen::default()
        };
        assert!(
            no_movie.world_hidden(),
            "no movie plays an Outro: the world stays hidden until the scene is down"
        );
    }
}
