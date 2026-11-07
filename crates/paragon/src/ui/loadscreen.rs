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

use crate::scripting::ScriptWorld;
use crate::world::level::{LevelRoot, ModuleLoaded};
use bevy::prelude::*;
use bevy::render::render_resource::PipelineCache;
use bevy::render::{Render, RenderApp, RenderSystems};
use paragon_core::GameMode;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Paragon's own gates, not the exe's: the exe has no time or frame count here. `GameModeLoading::SetLoadKind` (0x006C63F0,
/// decompiled) only chooses the scene and begins the load's state machine; the screen leaves when that is done (the
/// `!loading` test below, the engine's own condition) and the movie plays its Outro. What these three add is for this port's
/// pipeline compiles, which run in the background after the load is done (Bevy compiles pipelines on its own threads): the
/// least time the screen stays, in seconds (the movie's intro is not cut short), the most (a load that never settles is shown
/// anyway), and the frames in a row with nothing compiling before the area counts as ready to draw.
const SHOWN_LEAST: f32 = 0.6;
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
            .add_systems(Update, (run, show_backdrop).chain());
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
    /// The world is not drawn: the scene is up, and not yet in its Outro. The world shows from the Outro's start (the
    /// scene's Hide gives world rendering back first, 0x00A55910), the movie fading over it.
    pub fn world_hidden(&self) -> bool {
        self.up && !(self.outro && self.movie)
    }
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

/// The hint `SetLoadHint` gave: the row of the 2DA, its `StrRef`, the talk table's text.
fn hint_text(
    install: &crate::world::level::Install,
    talks: &crate::conversation::dialogue::Talks,
    hint: (i32, i32),
) -> String {
    let (row, table) = hint;
    let index = &install.0;
    let found = index.worksheet_rows(table).ok().and_then(|rows| {
        let at = rows.iter().copied().find(|r| *r == row)?;
        index.worksheet_cell(table, at, "StrRef").ok()?.number()
    });
    found
        .filter(|id| *id > 0.0)
        .and_then(|id| talks.string(id as u32))
        .unwrap_or_default()
}

#[allow(clippy::too_many_arguments)]
fn run(
    mut screen: ResMut<LoadScreen>,
    mut script: ResMut<ScriptWorld>,
    install: Res<crate::world::level::Install>,
    talks: Res<crate::conversation::dialogue::Talks>,
    module: Res<ModuleLoaded>,
    compiling: Res<Compiling>,
    roots: Query<(), With<LevelRoot>>,
    meshes: Query<(), With<Mesh3d>>,
    mut last_mode: Local<GameMode>,
    mut last_sent: Local<bool>,
) {
    let mode = script.0.interface.game_mode;
    // A save's loading mode (kind 3) shows the Saving scene, not this one (saving.rs).
    let loading = mode == GameMode::Loading && script.0.interface.loading_kind != 3;
    // Begun: the load mode is entered (a saved game, a transition), or the module's first area of a new game is made.
    if (loading && *last_mode != GameMode::Loading) || (module.sent && !*last_sent && !module.from_save) {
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
        if let Some(h) = script.0.interface.load_hint.take() {
            screen.hint = hint_text(&install, &talks, h);
        }
        // Only the Loading scene shows the hint; a hint a "?" is in is a missing string, which the movie ignores.
        screen.kind = std::mem::take(&mut screen.next);
        // 0x006C6060: the world map's scene up (GUIWorldMap +0xBC) and a travel under way (WorldMap +0xA8 non-zero).
        if screen.world_map && script.0.interface.world_map.travel.state != 0 {
            screen.kind = Kind::WorldMap;
        }
        screen.text = if screen.kind == Kind::Town && !screen.hint.contains('?') {
            screen.hint.clone()
        } else {
            String::new()
        };
        info!("load screen: {:?} up (hint {:?})", screen.kind, screen.text);
    }
    // Load step 7 waits on the world map's movie only while the load's screen is the world map (+0x14C == 0x10) and its scene is
    // up (GUIWorldMap +0xBC; 0x006C91F2, 0x006C9206): the script world holds POSTLOADEXIT under the same two tests.
    script
        .0
        .set_world_map_load_screen(screen.up && screen.kind == Kind::WorldMap && screen.world_map);
    if !screen.up {
        return;
    }
    let shown = screen.since.map_or(0.0, |t| t.elapsed().as_secs_f32());
    if !screen.outro {
        // The engine's own condition (the load mode over) and the draw's: a level with meshes, nothing compiling.
        let ready = !loading && !roots.is_empty() && !meshes.is_empty() && compiling.0.load(Ordering::Relaxed) == 0;
        screen.calm = if ready { screen.calm + 1 } else { 0 };
        // PARAGON_LOAD_SCREEN_HOLD=<seconds>: the least time shown, to look at the screen.
        let least = std::env::var("PARAGON_LOAD_SCREEN_HOLD")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(SHOWN_LEAST);
        if (screen.calm >= CALM_FRAMES && shown >= least) || shown > SHOWN_MOST.max(least) {
            screen.outro = true;
            info!("load screen: the area is ready after {shown:.1} s");
        }
    }
    if screen.outro && (!screen.movie || screen.kind == Kind::WorldMap || screen.closed || shown > SHOWN_MOST + 5.0) {
        screen.up = false;
        screen.outro = false;
        script.0.set_world_map_load_screen(false);
        info!("load screen: down");
    }
}
