//! The loading screen (issue #87): while an area is built the engine shows a screen over the world, and shows the world
//! when the area is ready to draw. Paragon showed the area half-built: flat fog colour while pipelines and textures
//! arrived.
//!
//! What the engine does (DAOLib dev/GUI.md "Loading screen choice", dev/LOAD_EVENTS.md; lib-agent-2): `GameModeLoading`
//! (0x006C63F0) shows a scene by the loading kind: 2 (a saved game) and 8 (a new game) Loading 0x0E, the `load_town`
//! movie; 3 Saving; 4 and 5 Loading or LightLoading unless the world map is usable; 7 (`DoAreaTransition`) only the
//! world map when its scene is up, else no `SetScreen`. The scene's bit 1 switches world rendering off while it is
//! shown. The movie's text is `GUILoading.LoadingText`, which `SetLoadHint` (script command 322) gives from a 2DA's
//! `StrRef` column (0x00660EE0, table 206 `loadhints` by default). On leaving, the engine plays the movie's `Outro`,
//! and the scene is closed when the movie sets `_root.WaitingToBeStopped` (0x0051AE72).
//!
//! What is here: the screen is up from the frame the load mode (9) begins, from a save or a transition, or the module's
//! first area of a new game, and is taken down when the engine's load mode is over and the area is ready to draw: the
//! level and its meshes are there and the render world has no pipeline still compiling for a few frames in a row. The
//! world keeps rendering behind an opaque black node (bit 1 reads "rendering off"; it must render for its pipelines to
//! compile). With the `gui` feature the node has the game's movie over it (gui.rs), without it the frame is plain
//! black.
//!
//! Which scene (lib-agent-2, 2026-10-19, `%TEMP%\lib-agent-2-loadscr.md`): a transition's own request (kind 7) shows
//! nothing; its first state finds the area and shows LightLoading 0x21 when the area is in the list in memory (state
//! 5), Loading 0x0E when another list is swapped in (state 4); a saved game (kind 2) and a new game (kind 8) show
//! Loading. Only Loading shows the hint. CustomLoading and the fade screen are never chosen, and SetLoadImage is a
//! stub.
//!
//! Stand-ins: the Saving screen is not made; the list in memory is the current area's list (the
//! engine keeps a list it fast-loaded as well, which is not modelled).

use crate::scripting::rules;
use crate::world::level::{LevelRoot, module_events::ModuleLoaded};
use bevy::prelude::*;
use bevy::render::render_resource::PipelineCache;
use bevy::render::{Render, RenderApp, RenderSystems};
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::gui::scenes::SceneLeave;
use paragon_core::gui::{GameMode, Interface};
use paragon_core::save::marks::SaveMarks;
use paragon_core::world::state::object_table::Objects;
use paragon_core::world::worldmap::WorldMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Paragon's own gates, not the exe's: the exe has no time or frame count here. `GameModeLoading::SetLoadKind`
/// (0x006C63F0, decompiled) only chooses the scene and begins the load's state machine; the screen leaves when that is
/// done (the `!loading` test below, the engine's own condition) and the movie plays its Outro. What these add is for
/// this port's background work, the pool's textures and clips and the pipelines Bevy compiles on its own threads,
/// which go on after the load is done: the bounds of a [`Wait`] on them, and the frames in a row with nothing pending
/// before the area counts as ready to draw.
const CALM_FRAMES: u32 = 3;

/// The longest a [`Wait`] goes on with its work not shrinking: master's whole-load cap of 40 s (October's load screen,
/// #87), kept as the stall bound once progress could be seen.
pub(crate) const WAIT_STALL: Duration = Duration::from_secs(40);

/// The longest a [`Wait`] goes on in all, progress or none: work finished as fast as more is queued never stalls, so
/// without it the wait could last for ever. The slowest honest load sets it. Release builds are ready in at most 9.7 s
/// over the campaign's 237 areas (dev/AREAS.md); the unoptimized build at about 5 FPS had drained only 981 of 3,145
/// queued textures and clips when the old 40 s cap closed the screen (dev/PERF_WINDOWS.md, "Slow loading"), so at that
/// rate its whole load takes about 130 s. Three minutes lets that finish with room to spare, and a wedged load still
/// ends.
pub(crate) const WAIT_MOST: Duration = Duration::from_secs(180);

/// How long the movie's Outro may run once the area is ready (`load_town`'s, sped up in `drive_movies` to about
/// 0.3 s) before the scene closes without its end, as master's cap gave it (`SHOWN_MOST + 5.0`).
const OUTRO_MOST: Duration = Duration::from_secs(5);

/// Paragon's own bound on waiting for background work (the load screen's, a portrait's), with no exe counterpart:
/// it gives up when its work has not shrunk for [`WAIT_STALL`], or has lasted [`WAIT_MOST`] whatever its progress.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Wait {
    began: Instant,
    progressed: Instant,
    remaining: Option<usize>,
}

/// Why a [`Wait`] gave up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GaveUp {
    /// No progress for [`WAIT_STALL`].
    Stalled,
    /// [`WAIT_MOST`] in all, with progress still being made.
    Ceiling,
}

impl Wait {
    pub(crate) fn begin(now: Instant) -> Self {
        Self {
            began: now,
            progressed: now,
            remaining: None,
        }
    }

    /// Notes the work still to do: less than last time is progress.
    pub(crate) fn note(&mut self, remaining: usize, now: Instant) {
        if self.remaining.is_some_and(|last| remaining < last) {
            self.progressed = now;
        }
        self.remaining = Some(remaining);
    }

    /// Progress the count does not show (a step of the waiter's own).
    pub(crate) fn progress(&mut self, now: Instant) {
        self.progressed = now;
    }

    /// The time since the wait began.
    pub(crate) fn elapsed(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.began)
    }

    /// The time since the last progress.
    fn idle(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.progressed)
    }

    /// Whether the wait is over without its work done, and why.
    pub(crate) fn gave_up(&self, now: Instant) -> Option<GaveUp> {
        if self.elapsed(now) > WAIT_MOST {
            Some(GaveUp::Ceiling)
        } else if self.idle(now) > WAIT_STALL {
            Some(GaveUp::Stalled)
        } else {
            None
        }
    }
}

/// Which scene: Loading 0x0E (the `load_town` movie, with the hint), LightLoading 0x21 (`load_light`, the word alone),
/// or the world map 0x10, which a load shows in their place when the map is usable (0x006C6060, read in the GOG exe:
/// its scene is up and a travel is under way, `WorldMap` +0xA8 non-zero); it has no outro and is hidden when the load
/// is over (gui_map.rs's `travel`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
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
#[derive(Resource, Default, Reflect)]
#[reflect(Resource)]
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
    /// The movies are drawn over the game's frame (gui.rs, #179), which is black under them while the world is not
    /// drawn: the backdrop node, which would lie over them, is not shown.
    pub over_frame: bool,
    /// The wait on the area's background work, from the screen up; the Outro's own from when it begins.
    #[reflect(ignore)]
    wait: Option<Wait>,
    calm: u32,
    pending: bool,
    /// The text shown on the loading screen from the last `SetLoadHint` (`0x00652730`) or tip fallback:
    /// vanilla `GUILoading::Close` (`0x0072E250`) clears `loadingText` on close; Paragon's tip fallback is
    /// documented in `docs/DIFFERENCES.md`.
    hint: String,
}

/// Pipelines still compiling in the render world, as it counted them last frame.
#[derive(Resource, Clone, Default)]
pub(crate) struct Compiling(Arc<AtomicUsize>);

impl Compiling {
    pub(crate) fn waiting(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }

    pub(crate) fn is_compiling(&self) -> bool {
        self.waiting() > 0
    }
}

#[derive(Component)]
struct Backdrop;

pub struct LoadScreenPlugin;

/// The load screen's frame, before GUI systems read and update the map.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct LoadScreenUpdate;

impl Plugin for LoadScreenPlugin {
    fn build(&self, app: &mut App) {
        let compiling = Compiling::default();
        app.init_resource::<LoadScreen>()
            .insert_resource(compiling.clone())
            .add_systems(Startup, spawn_backdrop)
            .add_systems(
                Update,
                (run.in_set(LoadScreenUpdate), show_backdrop)
                    .chain()
                    .in_set(crate::frame::InterfacePhase::LoadScreen),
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
    /// world-off bit of its `b`: Loading and LightLoading, not the world map), and it is not yet in its Outro. The
    /// world shows from the Outro's start (the scene's Hide gives world rendering back first, 0x00A55910), the movie
    /// fading over it.
    pub fn world_hidden(&self) -> bool {
        self.up && paragon_core::gui::scenes::gui_scene_on_show(self.kind.b()).world_off && !(self.outro && self.movie)
    }

    /// Whether an area load is still in progress (pending or still waiting for meshes, assets, and
    /// shader pipelines to settle before the load screen begins its outro).
    pub fn loading_in_progress(&self) -> bool {
        self.pending || (self.up && !self.outro)
    }

    /// Mark the load screen pending so the next [`LoadScreenUpdate`] brings it up using `self.next` even when
    /// `GameMode::Loading` was re-entered from itself.
    pub(crate) fn request_show(&mut self) {
        if !self.up {
            self.pending = true;
        }
    }

    /// The screen is up, through its Outro until the scene is down, or a load has begun that puts it up next frame.
    #[cfg(feature = "remote")]
    pub fn shown(&self) -> bool {
        self.up || self.pending
    }
}

/// The engine's load mode (9) is under way for a load, not a save: a save's loading mode (kind 3) shows the Saving
/// scene, not this one (saving.rs).
#[cfg(feature = "remote")]
pub fn load_mode(world: &paragon_core::world::World) -> bool {
    is_load(world.game_mode_controller().mode(), world.interface())
}

fn is_load(mode: GameMode, interface: &Interface) -> bool {
    mode == GameMode::Loading && interface.loading_kind != 3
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

/// Cached spoiler-free gameplay tips read once per campaign from `deathhints` (m2da table 205, falling back
/// to `loadhints` table 206) so saves and area transitions without an explicit script `SetLoadHint` display
/// real Dragon Age tips instead of blank text or late-game story spoilers.
#[derive(Default)]
struct DefaultHints {
    loaded_campaign: Option<String>,
    hints: Vec<String>,
    next_index: usize,
}

impl DefaultHints {
    fn pick(
        &mut self,
        install: Option<&crate::world::level::Install>,
        talks: Option<&crate::conversation::dialogue::talks::Talks>,
        campaign: Option<&str>,
    ) -> Option<String> {
        let campaign_key = campaign.unwrap_or("Single Player");
        if self.loaded_campaign.as_deref() != Some(campaign_key) {
            let (Some(install), Some(talks)) = (install, talks) else {
                return None;
            };
            self.loaded_campaign = Some(campaign_key.to_owned());
            self.hints.clear();
            let data = crate::scripting::install_data::InstallData::new(&install.0, None);
            for (table, min_row) in [
                (paragon_core::tables::deathhints::ID, 0),
                (paragon_core::tables::loadhints::ID, 2),
            ] {
                let count = paragon_core::world::game::Data::m2da_rows(&data, table, "").unwrap_or(0);
                for idx in 0..count {
                    let Some(row) = paragon_core::world::game::Data::m2da_row_id(&data, table, idx, "") else {
                        continue;
                    };
                    if row < min_row {
                        continue;
                    }
                    if let Some(strref) = paragon_core::gui::script_commands::set_load_hint(&data, table, row)
                        && let Some(text) = talks.string(strref)
                        && !text.trim().is_empty()
                    {
                        self.hints.push(text);
                    }
                }
                if !self.hints.is_empty() {
                    break;
                }
            }
            if !self.hints.is_empty() {
                let seed = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| (d.as_secs() as usize) ^ (d.subsec_micros() as usize));
                self.next_index = seed % self.hints.len();
            }
        }
        if self.hints.is_empty() {
            return None;
        }
        let chosen = self.hints[self.next_index % self.hints.len()].clone();
        self.next_index = (self.next_index + 1) % self.hints.len();
        Some(chosen)
    }
}

/// Visible HUD portrait readiness gate for [`LoadScreen`]: waits until every party member and summon
/// drawn in the current scene has finished its first portrait render (or been abandoned by the studio) so
/// the party portrait bar does not visibly pop in after the loading screen drops.
#[cfg(feature = "gui")]
#[derive(bevy::ecs::system::SystemParam)]
struct PortraitGate<'w, 's> {
    studio: Option<Res<'w, crate::ui::portrait::Studio>>,
    names: Option<Res<'w, crate::ui::portrait::PortraitNames>>,
    rig: Option<Res<'w, crate::ui::portrait::PortraitRig>>,
    tree: Option<Res<'w, crate::ui::gui::SharedTree>>,
    drawings: crate::scripting::objects::ObjectDrawings<'w, 's>,
}

#[cfg(feature = "gui")]
impl PortraitGate<'_, '_> {
    fn pending(&self) -> usize {
        let (Some(studio), Some(names), Some(_rig), Some(tree)) = (
            self.studio.as_deref(),
            self.names.as_deref(),
            self.rig.as_deref(),
            self.tree.as_deref(),
        ) else {
            return 0;
        };
        studio.pending_hud_portraits(&tree.lock(), names, &self.drawings)
    }
}

#[cfg(not(feature = "gui"))]
#[derive(bevy::ecs::system::SystemParam)]
struct PortraitGate;

#[cfg(not(feature = "gui"))]
impl PortraitGate {
    fn pending(&self) -> usize {
        0
    }
}

/// The load screen's frame. The load's kind chooses the world map as its screen where `SetLoadKind` (0x006C63F0) calls
/// `UseWorldMapAsScreen`: CALLs 0x006C647A, 0x006C64AC and 0x006C64CF.
fn run(
    mut screen: ResMut<LoadScreen>,
    (install, talks, active_campaign, mut default_hints): (
        Option<Res<crate::world::level::Install>>,
        Option<Res<crate::conversation::dialogue::talks::Talks>>,
        Option<Res<crate::save::savegame::loading::ActiveCampaign>>,
        Local<DefaultHints>,
    ),
    module: Option<Res<ModuleLoaded>>,
    (compiling, pending_assets): (Res<Compiling>, Option<Res<crate::world::level::pending::PendingAssets>>),
    portraits: PortraitGate,
    roots: Query<(), With<LevelRoot>>,
    meshes: Query<(), With<Mesh3d>>,
    (mut last_mode, mut last_sent, mut saw_loading): (Local<GameMode>, Local<bool>, Local<bool>),
    object_table: Option<Res<Objects>>,
    controller: Option<Res<GameModeController>>,
    interface: Option<ResMut<Interface>>,
    marks: Option<Res<SaveMarks>>,
    world_map: Option<ResMut<WorldMap>>,
    (generation, mut last_hold): (Option<Res<rules::RulesReplaced>>, Local<Option<(u32, bool)>>),
) {
    let (Some(module), Some(_), Some(controller), Some(mut interface), Some(marks), Some(mut world_map)) =
        (module, object_table, controller, interface, marks, world_map)
    else {
        return;
    };
    let mode = controller.mode();
    let loading = is_load(mode, &interface);
    if loading {
        *saw_loading = true;
    }
    // Begun: the load mode is entered (a saved game, a transition, or a new game), or a direct area
    // launch (without GameMode::Loading) sends its module's first area events. Skipping the `module.sent`
    // fallback once `GameMode::Loading` has run prevents a duplicate load screen flash right after New Game.
    if !screen.pending
        && ((loading && *last_mode != GameMode::Loading)
            || (!*saw_loading && module.sent && !*last_sent && !marks.loaded_from_save()))
    {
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
        screen.wait = Some(Wait::begin(Instant::now()));
        // SetLoadHint resolved its row when it was called (core); a text the talk table lacks leaves the earlier one.
        let mut script_hint_set = false;
        if let Some(talks) = talks.as_deref()
            && interface.load_hint.is_some()
            && let Some(text) = interface.load_hint.take().and_then(|strref| talks.string(strref))
        {
            screen.hint = text;
            script_hint_set = true;
        }
        // Only the Loading scene shows the hint.
        screen.kind = std::mem::take(&mut screen.next);
        // 0x006C6060: the world map's scene up (GUIWorldMap +0xBC, the test at 0x006C6077) and a travel under way
        // (WorldMap +0xA8 non-zero), called by `SetLoadKind` for the kinds 4, 5 and 7 alone (CALLs 0x006C647A,
        // 0x006C64AC, 0x006C64CF); the area load steps' kind that follows leaves the screen they chose (core's
        // `loading_world_map_asked`).
        if paragon_core::gui::system::keeps_world_map_up(
            interface.loading_world_map_asked,
            screen.world_map,
            world_map.travel_state().number(),
        ) {
            screen.kind = Kind::WorldMap;
        }
        let screen = &mut *screen;
        if screen.kind == Kind::Town {
            if !script_hint_set
                && let Some(tip) = default_hints.pick(
                    install.as_deref(),
                    talks.as_deref(),
                    active_campaign.as_deref().map(|c| c.0.as_str()),
                )
            {
                screen.hint = tip;
            }
            screen.text.clone_from(&screen.hint);
        } else {
            screen.text.clear();
        }
        info!("load screen: {:?} up (hint {:?})", screen.kind, screen.text);
    }
    if screen.up {
        let remaining =
            pending_assets.as_ref().map_or(0, |p| p.remaining()) + compiling.waiting() + portraits.pending();
        advance_outro(
            &mut screen,
            loading,
            world_map.holds_load(),
            remaining,
            !roots.is_empty() && !meshes.is_empty(),
            Instant::now(),
        );
    }
    let held = screen.up && screen.kind == Kind::WorldMap && screen.world_map;
    let hold = (generation.as_deref().map_or(0, |generation| generation.0), held);
    if *last_hold != Some(hold) || world_map.is_added() {
        *last_hold = Some(hold);
        world_map.set_load_screen(held);
    }
}

fn advance_outro(
    screen: &mut ResMut<LoadScreen>,
    loading: bool,
    travelling: bool,
    remaining: usize,
    drew_level: bool,
    now: Instant,
) {
    // Worked on a copy, written back only when it changes, so a frame that changes nothing leaves the screen unchanged.
    let mut wait = screen.wait.unwrap_or_else(|| Wait::begin(now));
    let shown = wait.elapsed(now).as_secs_f32();
    if !screen.outro {
        // The engine's own condition (the load mode over) and the draw's: a level with meshes, nothing pending.
        let ready = !loading && drew_level && remaining == 0;
        wait.note(remaining, now);
        // Step 7 waits on the route movie (0x006C91F2), even after the last asset arrives.
        // Dropping the map would release the hold before arrival. A wedged movie still has WAIT_MOST.
        if travelling {
            wait.progress(now);
        }
        let calm = if ready { screen.calm + 1 } else { 0 };
        if screen.calm != calm {
            screen.calm = calm;
        }
        if screen.calm >= CALM_FRAMES {
            screen.outro = true;
            info!("load screen: the area is ready after {shown:.1} s");
        } else if let Some(gave_up) = wait.gave_up(now) {
            screen.outro = true;
            warn!("load screen: gave up ({gave_up:?}) after {shown:.1} s, {remaining} assets and pipelines pending");
        }
        if screen.outro {
            // The Outro's own time runs from here.
            wait.progress(now);
        }
    }
    if screen.wait != Some(wait) {
        screen.wait = Some(wait);
    }
    // The scene's close (`GUIScene::Close` 0x00A55910): only a scene whose `b` has the outro bit waits on its movie's
    // Outro (`load_town`, accelerated in `drive_movies` so ready areas reveal smoothly in ~0.3 s); LightLoading and
    // the world map close at once.
    let waits = paragon_core::gui::scenes::gui_scene_close(screen.kind.b()).leave == SceneLeave::PlayOutro;
    let outro_stalled = wait.idle(now) > OUTRO_MOST;
    if screen.outro && (!screen.movie || !waits || screen.closed || outro_stalled) {
        screen.up = false;
        screen.outro = false;
        info!("load screen: down");
    }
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

    /// `GUIScene::OnShow` (0x00A55820) switches the world off only for a scene whose b has bit 1 (0x00A55850): Loading
    /// and LightLoading hide the world while up, the world map serving as the load screen (b 8) leaves it drawn.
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

    #[test]
    fn module_sent_does_not_flash_second_load_screen_after_game_mode_loading() {
        use super::{Compiling, LoadScreenPlugin, ModuleLoaded};
        use bevy::prelude::*;
        use paragon_core::game_modes::game_mode_controller::GameModeController;
        use paragon_core::gui::{GameMode, Interface};
        use paragon_core::save::marks::SaveMarks;
        use paragon_core::world::state::object_table::Objects;
        use paragon_core::world::worldmap::WorldMap;

        let mut app = App::new();
        app.add_plugins(LoadScreenPlugin)
            .init_resource::<ModuleLoaded>()
            .init_resource::<Objects>()
            .init_resource::<GameModeController>()
            .init_resource::<Interface>()
            .init_resource::<SaveMarks>()
            .init_resource::<WorldMap>();
        app.world_mut()
            .spawn((crate::world::level::LevelRoot, Mesh3d::default()));

        // Enter GameMode::Loading (as New Game does) -> brings up LoadScreen.
        app.world_mut()
            .resource_mut::<GameModeController>()
            .set_mode_for_test(GameMode::Loading);
        app.update();
        assert!(app.world().resource::<LoadScreen>().up);

        // Leave GameMode::Loading and let CALM_FRAMES complete -> LoadScreen drops.
        app.world_mut()
            .resource_mut::<GameModeController>()
            .set_mode_for_test(GameMode::Explore);
        for _ in 0..super::CALM_FRAMES {
            app.update();
        }
        assert!(!app.world().resource::<LoadScreen>().up);

        // ModuleLoaded::sent flipping after GameMode::Loading must NOT reopen a second LoadScreen.
        app.world_mut().resource_mut::<ModuleLoaded>().sent = true;
        app.update();
        assert!(
            !app.world().resource::<LoadScreen>().up,
            "module.sent must not flash a second load screen after GameMode::Loading already ran"
        );
        // Keep Compiling referenced so test stays aligned with system state.
        assert_eq!(
            app.world()
                .resource::<Compiling>()
                .0
                .load(std::sync::atomic::Ordering::Relaxed),
            0
        );
    }

    #[test]
    fn load_screen_waits_for_pending_assets_before_outro() {
        use super::{LoadScreenPlugin, ModuleLoaded};
        use crate::world::level::pending::PendingAssets;
        use bevy::prelude::*;
        use paragon_core::game_modes::game_mode_controller::GameModeController;
        use paragon_core::gui::{GameMode, Interface};
        use paragon_core::save::marks::SaveMarks;
        use paragon_core::world::state::object_table::Objects;
        use paragon_core::world::worldmap::WorldMap;

        let mut app = App::new();
        app.add_plugins(LoadScreenPlugin)
            .init_resource::<ModuleLoaded>()
            .init_resource::<Objects>()
            .init_resource::<GameModeController>()
            .init_resource::<Interface>()
            .init_resource::<SaveMarks>()
            .init_resource::<WorldMap>()
            .init_resource::<PendingAssets>();
        app.world_mut()
            .spawn((crate::world::level::LevelRoot, Mesh3d::default()));

        // Enter GameMode::Loading -> LoadScreen goes up.
        app.world_mut()
            .resource_mut::<GameModeController>()
            .set_mode_for_test(GameMode::Loading);
        app.update();
        assert!(app.world().resource::<LoadScreen>().up);

        // Queue a pending background image and leave GameMode::Loading.
        app.world_mut().resource_mut::<PendingAssets>().push_test_pending();
        // A slow frame crossed the stall bound while one of two jobs completed: progress, so the wait goes on.
        {
            let mut screen = app.world_mut().resource_mut::<LoadScreen>();
            let began = std::time::Instant::now() - (super::WAIT_STALL + std::time::Duration::from_secs(1));
            let mut wait = super::Wait::begin(began);
            wait.note(2, began);
            screen.wait = Some(wait);
        }
        app.world_mut()
            .resource_mut::<GameModeController>()
            .set_mode_for_test(GameMode::Explore);

        // Even after CALM_FRAMES updates, LoadScreen must remain up while PendingAssets is non-empty.
        for _ in 0..(super::CALM_FRAMES + 2) {
            app.update();
        }
        assert!(
            app.world().resource::<LoadScreen>().up,
            "load screen must wait until PendingAssets finishes draining"
        );

        // Once PendingAssets drains, CALM_FRAMES brings LoadScreen down cleanly.
        app.world_mut().resource_mut::<PendingAssets>().advance_generation();
        for _ in 0..super::CALM_FRAMES {
            app.update();
        }
        assert!(!app.world().resource::<LoadScreen>().up);
    }

    /// Denerim to Haven took over 40 seconds with no assets pending. The load screen must not
    /// release the travel hold (GameModeLoading::AreaLoadSteps 0x006C91F2) while the route plays.
    #[test]
    fn a_long_world_map_leg_does_not_count_as_an_asset_stall() {
        use super::{WAIT_MOST, WAIT_STALL, Wait, advance_outro};
        use bevy::ecs::system::RunSystemOnce;
        use bevy::prelude::*;
        use std::time::{Duration, Instant};

        let mut world = World::new();
        let began = Instant::now();
        let mut wait = Wait::begin(began);
        wait.note(0, began);
        world.insert_resource(LoadScreen {
            kind: Kind::WorldMap,
            up: true,
            world_map: true,
            wait: Some(wait),
            ..default()
        });
        world
            .run_system_once(move |mut screen: ResMut<LoadScreen>| {
                let after = |limit| began + limit + Duration::from_secs(1);
                advance_outro(&mut screen, true, true, 0, true, after(WAIT_STALL));
                assert!(screen.up);
                advance_outro(&mut screen, true, true, 0, true, after(WAIT_MOST));
                assert!(!screen.up);
            })
            .unwrap();
    }

    /// A wait whose work keeps shrinking is not stalled, but ends at the ceiling all the same; one whose work stops
    /// shrinking ends after the stall bound; a count that rises is no progress.
    #[test]
    fn wait_gives_up_at_the_ceiling_under_steady_churn_and_after_a_stall() {
        use super::{GaveUp, WAIT_MOST, WAIT_STALL, Wait};
        use std::time::{Duration, Instant};

        let t0 = Instant::now();
        let mut churn = Wait::begin(t0);
        churn.note(10, t0);
        let second = Duration::from_secs(1);
        let mut at = t0;
        // One job done and one queued every second: the count drops, then rises back.
        while at < t0 + WAIT_MOST {
            at += second;
            churn.note(9, at);
            churn.note(10, at);
            assert_eq!(churn.gave_up(at), None, "{:?} in", at - t0);
        }
        at += second;
        churn.note(9, at);
        assert_eq!(churn.gave_up(at), Some(GaveUp::Ceiling));

        let mut stuck = Wait::begin(t0);
        stuck.note(3, t0);
        stuck.note(4, t0 + second);
        assert_eq!(stuck.gave_up(t0 + WAIT_STALL), None);
        assert_eq!(stuck.gave_up(t0 + WAIT_STALL + second), Some(GaveUp::Stalled));
        stuck.progress(t0 + WAIT_STALL);
        assert_eq!(stuck.gave_up(t0 + WAIT_STALL + second), None);
    }

    /// The screen comes down at the ceiling even while the load keeps making progress.
    #[test]
    fn load_screen_gives_up_at_the_ceiling_while_assets_keep_arriving() {
        use super::{LoadScreenPlugin, ModuleLoaded, WAIT_MOST, Wait};
        use crate::world::level::pending::PendingAssets;
        use bevy::prelude::*;
        use paragon_core::game_modes::game_mode_controller::GameModeController;
        use paragon_core::gui::{GameMode, Interface};
        use paragon_core::save::marks::SaveMarks;
        use paragon_core::world::state::object_table::Objects;
        use paragon_core::world::worldmap::WorldMap;

        let mut app = App::new();
        app.add_plugins(LoadScreenPlugin)
            .init_resource::<ModuleLoaded>()
            .init_resource::<Objects>()
            .init_resource::<GameModeController>()
            .init_resource::<Interface>()
            .init_resource::<SaveMarks>()
            .init_resource::<WorldMap>()
            .init_resource::<PendingAssets>();
        app.world_mut()
            .spawn((crate::world::level::LevelRoot, Mesh3d::default()));
        app.world_mut()
            .resource_mut::<GameModeController>()
            .set_mode_for_test(GameMode::Loading);
        app.update();
        assert!(app.world().resource::<LoadScreen>().up);
        app.world_mut()
            .resource_mut::<GameModeController>()
            .set_mode_for_test(GameMode::Explore);
        app.world_mut().resource_mut::<PendingAssets>().push_test_pending();

        // Up for one second short of the ceiling, the last job done just now and another still queued.
        let now = std::time::Instant::now();
        let began = now - (WAIT_MOST - std::time::Duration::from_secs(1));
        let mut wait = Wait::begin(began);
        wait.note(2, began);
        wait.note(1, now);
        app.world_mut().resource_mut::<LoadScreen>().wait = Some(wait);
        app.update();
        assert!(
            app.world().resource::<LoadScreen>().up,
            "under the ceiling with progress, the screen waits"
        );

        // Past the ceiling, still with progress: the screen gives up and, with no movie, comes down at once.
        let began = now - (WAIT_MOST + std::time::Duration::from_secs(1));
        let mut wait = Wait::begin(began);
        wait.note(2, began);
        wait.note(1, now);
        app.world_mut().resource_mut::<LoadScreen>().wait = Some(wait);
        app.update();
        assert!(!app.world().resource::<LoadScreen>().up);
    }

    #[test]
    fn load_screen_keeps_hints_containing_question_marks() {
        use super::{LoadScreenPlugin, ModuleLoaded};
        use crate::conversation::dialogue::talks::Talks;
        use bevy::prelude::*;
        use paragon_core::game_modes::game_mode_controller::GameModeController;
        use paragon_core::gui::{GameMode, Interface};
        use paragon_core::save::marks::SaveMarks;
        use paragon_core::world::state::object_table::Objects;
        use paragon_core::world::worldmap::WorldMap;
        use paragon_formats::{talk_tables, tlk};
        use std::sync::Arc;

        let mut tables = talk_tables::TalkTables::new();
        tables.push(talk_tables::Entry {
            name: "core".into(),
            file: "core".into(),
            female: false,
            table: Arc::new(
                tlk::Table::parse(tlk::encode(&[(100, Some("Low on health? Drink a poultice."))])).unwrap(),
            ),
        });

        let mut app = App::new();
        app.add_plugins(LoadScreenPlugin)
            .insert_resource(Talks::from_tables(tables))
            .init_resource::<ModuleLoaded>()
            .init_resource::<Objects>()
            .init_resource::<GameModeController>()
            .init_resource::<Interface>()
            .init_resource::<SaveMarks>()
            .init_resource::<WorldMap>();
        app.world_mut().resource_mut::<Interface>().load_hint = Some(100);
        app.world_mut()
            .resource_mut::<GameModeController>()
            .set_mode_for_test(GameMode::Loading);
        app.update();

        let screen = app.world().resource::<LoadScreen>();
        assert!(screen.up);
        assert_eq!(screen.text, "Low on health? Drink a poultice.");
    }

    #[cfg(feature = "gui")]
    #[test]
    fn load_screen_waits_for_visible_party_portraits_before_outro() {
        use super::{LoadScreenPlugin, ModuleLoaded};
        use crate::ui::gui::SharedTree;
        use crate::ui::portrait::{PortraitNames, PortraitRig, Studio};
        use bevy::prelude::*;
        use paragon_core::game_modes::game_mode_controller::GameModeController;
        use paragon_core::gui::GameMode;
        use paragon_core::gui::tree::Member;
        use paragon_core::save::marks::SaveMarks;
        use paragon_core::scripting::value::OBJECT_INVALID;
        use paragon_core::world::state::object::ObjectType;
        use paragon_core::world::worldmap::WorldMap;

        let mut app = App::new();
        paragon_core::world::World::install(app.world_mut());
        app.add_plugins(LoadScreenPlugin)
            .init_resource::<ModuleLoaded>()
            .init_resource::<SaveMarks>()
            .init_resource::<WorldMap>()
            .init_resource::<SharedTree>()
            .init_resource::<Studio>()
            .init_resource::<PortraitNames>()
            .insert_resource(PortraitRig::default());
        app.world_mut()
            .spawn((crate::world::level::LevelRoot, Mesh3d::default()));

        // Spawn two party members with live drawings in the scene.
        let m1 = crate::scripting::rules::rules_mut(app.world_mut()).add(
            ObjectType::Creature,
            "hero",
            "hero",
            OBJECT_INVALID,
            paragon_core::math::Vec3::ZERO,
        );
        let m2 = crate::scripting::rules::rules_mut(app.world_mut()).add(
            ObjectType::Creature,
            "alistair",
            "alistair",
            OBJECT_INVALID,
            paragon_core::math::Vec3::ZERO,
        );
        crate::scripting::objects::spawn_drawing(app.world_mut(), m1, ());
        crate::scripting::objects::spawn_drawing(app.world_mut(), m2, ());
        {
            let tree = app.world().resource::<SharedTree>().clone();
            let mut tree = tree.lock();
            tree.members.push(Member { id: m1, ..default() });
            tree.members.push(Member { id: m2, ..default() });
        }

        app.world_mut()
            .resource_mut::<GameModeController>()
            .set_mode_for_test(GameMode::Loading);
        app.update();
        assert!(app.world().resource::<LoadScreen>().up);

        // Leave GameMode::Loading while both portraits are still unrendered: LoadScreen must stay up.
        app.world_mut()
            .resource_mut::<GameModeController>()
            .set_mode_for_test(GameMode::Explore);
        for _ in 0..(super::CALM_FRAMES + 2) {
            app.update();
        }
        assert!(
            app.world().resource::<LoadScreen>().up,
            "load screen must wait while visible HUD portraits are still pending"
        );

        // Finish first portrait: still waiting on second.
        app.world_mut()
            .resource_mut::<PortraitNames>()
            .0
            .insert(m1, "portrait_hero0".into());
        for _ in 0..(super::CALM_FRAMES + 2) {
            app.update();
        }
        assert!(
            app.world().resource::<LoadScreen>().up,
            "load screen must wait until all visible HUD portraits finish"
        );

        // Finish second portrait: CALM_FRAMES brings LoadScreen down cleanly.
        app.world_mut()
            .resource_mut::<PortraitNames>()
            .0
            .insert(m2, "portrait_alistair1".into());
        for _ in 0..super::CALM_FRAMES {
            app.update();
        }
        assert!(!app.world().resource::<LoadScreen>().up);
    }

    #[cfg(feature = "gui")]
    #[test]
    fn load_screen_does_not_hang_on_unspawned_or_chargen_portraits() {
        use super::{LoadScreenPlugin, ModuleLoaded};
        use crate::ui::gui::SharedTree;
        use crate::ui::portrait::{PortraitNames, PortraitRig, Studio};
        use bevy::prelude::*;
        use paragon_core::game_modes::game_mode_controller::GameModeController;
        use paragon_core::gui::GameMode;
        use paragon_core::gui::tree::Member;
        use paragon_core::save::marks::SaveMarks;
        use paragon_core::scripting::value::OBJECT_INVALID;
        use paragon_core::world::state::object::ObjectType;
        use paragon_core::world::worldmap::WorldMap;

        let mut app = App::new();
        paragon_core::world::World::install(app.world_mut());
        app.add_plugins(LoadScreenPlugin)
            .init_resource::<ModuleLoaded>()
            .init_resource::<SaveMarks>()
            .init_resource::<WorldMap>()
            .init_resource::<SharedTree>()
            .init_resource::<Studio>()
            .init_resource::<PortraitNames>()
            .insert_resource(PortraitRig::default());
        app.world_mut()
            .spawn((crate::world::level::LevelRoot, Mesh3d::default()));

        // Member with no drawing in the scene should never hold the load screen.
        let unspawned = crate::scripting::rules::rules_mut(app.world_mut()).add(
            ObjectType::Creature,
            "distant",
            "distant",
            OBJECT_INVALID,
            paragon_core::math::Vec3::ZERO,
        );
        app.world().resource::<SharedTree>().lock().members.push(Member {
            id: unspawned,
            ..default()
        });

        app.world_mut()
            .resource_mut::<GameModeController>()
            .set_mode_for_test(GameMode::Loading);
        app.update();
        app.world_mut()
            .resource_mut::<GameModeController>()
            .set_mode_for_test(GameMode::Explore);
        for _ in 0..super::CALM_FRAMES {
            app.update();
        }
        assert!(
            !app.world().resource::<LoadScreen>().up,
            "unspawned party member must not hang the load screen"
        );

        // During character creation (front_end == 1), spawned party members must not hold the load screen either.
        let chargen_member = crate::scripting::rules::rules_mut(app.world_mut()).add(
            ObjectType::Creature,
            "chargen_hero",
            "chargen_hero",
            OBJECT_INVALID,
            paragon_core::math::Vec3::ZERO,
        );
        crate::scripting::objects::spawn_drawing(app.world_mut(), chargen_member, ());
        {
            let tree = app.world().resource::<SharedTree>().clone();
            let mut tree = tree.lock();
            tree.front_end = 1;
            tree.members.push(Member {
                id: chargen_member,
                ..default()
            });
        }
        app.world_mut()
            .resource_mut::<GameModeController>()
            .set_mode_for_test(GameMode::Loading);
        app.update();
        app.world_mut()
            .resource_mut::<GameModeController>()
            .set_mode_for_test(GameMode::Explore);
        for _ in 0..super::CALM_FRAMES {
            app.update();
        }
        assert!(
            !app.world().resource::<LoadScreen>().up,
            "chargen front_end == 1 must not wait on party portraits"
        );
    }
}
