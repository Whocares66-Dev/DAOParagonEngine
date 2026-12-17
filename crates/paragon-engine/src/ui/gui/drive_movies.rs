//! The movies' drive each frame: the window's input given to them, their frames stepped, their calls served.

use crate::conversation::dialogue::talks::Talks;
use crate::ui::gui::lend::{Lend, Lending};
use crate::ui::gui::movies::{
    HUD, MovieView, Movies, PAPERDOLL_ART, Scene, advance_outro, blank_image, button_up, create_movie_view,
    outro_waiting_to_be_stopped, stop_movie, sync_buttons,
};
use crate::ui::gui::remote_hooks::GuiInput;
use crate::ui::gui::screen_messages::TalkAsked;
use crate::ui::gui::{GuiCalls, Messages, Shared, SharedTree};
use crate::ui::hud::GuiTaken;
use crate::world::level::Install;
use bevy::ecs::message::{MessageCursor, Messages as BevyMessages};
use bevy::input::mouse::MouseWheel;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use paragon_core::gui::pointer::{self, Call, MovieInfo, Viewport, ViewportCache};
use paragon_core::gui::tree::Invoke;
use paragon_gui::ime::{Message, ResultString};
use paragon_gui::keys;
use paragon_gui::keys::RawKey;
use paragon_gui::player::{ExternalValue, Gui};

mod input;
mod movie_view;
mod updates;

/// The most a frame steps the interface, in seconds: `IGraphicsInternal::UpdateFrame` (0x0052A470) gives `UpdateGUI`
/// the game's frame time where it is at most the double 0.10000000149011612 at 0x00AE7D70 (the compare at 0x0052A4B5),
/// else the float 0.1 at 0x00AE7BD8. The rest of UpdateFrame (the loading task's wait, the scenes' ticks, the physics
/// step and the render thread's) is Bevy's schedule.
const GUI_FRAME_STEP_LIMIT: f32 = 0.1;

/// Playback speed multiplier applied to `load_town`'s Outro fade (~0.3–0.5 s smooth fade-out over the settled 3D world
/// instead of vanilla's ~1.5 s fade or an abrupt pop).
const LOAD_OUTRO_TIME_SCALE: f32 = 5.0;

/// Intro warmup stepped immediately on Frame 0 when `load_town` or `load_light` opens (~2.5 s at 30 fps) so the
/// loading artwork, blood/parchment framing, spinning emblem, and hint text are all at full opacity the exact frame
/// the 3D scene blanks, rather than freezing on an alpha-0 black intro frame while level teardown/spawning runs.
const LOAD_INTRO_WARMUP_STEPS: usize = 75;
const LOAD_INTRO_STEP_MS: f64 = 1000.0 / 30.0;
/// Maximum step slice while playing an outro timeline (`load_town`, `savescreen`).
///
/// Half a 30 Hz Flash frame guarantees Ruffle's `Player::tick` executes at most one `run_frame()` per slice so an
/// accelerated outro can stop right on the final frame that sets `_root.WaitingToBeStopped` instead of wrapping to
/// Frame 1 (an opaque black cover on `load_town.gfx`) inside the same tick.
const OUTRO_STEP_SLICE_MS: f64 = 1000.0 / 60.0;

/// Steps `total_ms` in increments of at most `slice_ms`, stopping immediately once `tick_and_check` returns `true`.
fn tick_until_stopped(total_ms: f64, slice_ms: f64, mut tick_and_check: impl FnMut(f64) -> bool) {
    if total_ms <= 0.0 || slice_ms <= 0.0 {
        return;
    }
    let mut remaining = total_ms;
    while remaining > 0.0 {
        let step = remaining.min(slice_ms);
        remaining -= step;
        if tick_and_check(step) {
            break;
        }
    }
}

fn should_clear_conversation_line_outro(
    movie_name: &str,
    conversation: Option<&paragon_core::gui::views::ConversationView>,
) -> bool {
    movie_name == paragon_core::gui::views::CONVERSATION_MOVIE
        && conversation.is_some_and(|c| c.ready && !c.responses.is_empty())
}

fn is_loading_cover_movie(name: &str) -> bool {
    matches!(name, "load_town" | "load_light")
}

/// Whether `movie` may composite on screen while a loading task or world-hiding loading cover is active.
///
/// While `loading_task` (`GameMode::Loading`) runs, non-`FLAG_LOADING` movies are frozen (`runs_in_load == false`:
/// neither ticked nor delivered token updates). For `worldmap` travel (`loading_cover == false`), `bookback` and
/// `bookfront` keep framing the map, whereas `tooltips` must not composite a frozen pre-travel hover tooltip over it.
fn drawn_in_loading(movie: &str, loading_task: bool, loading_cover: bool) -> bool {
    if pointer::scene_flags(movie) & pointer::FLAG_LOADING != 0 {
        return true;
    }
    if loading_cover {
        return false;
    }
    !(loading_task && movie == "tooltips")
}

fn movie_step_dt(name: &str, outro_played: bool, dt: f32, time_scale: f32) -> f32 {
    let scale = if name == "load_town" && outro_played {
        time_scale * LOAD_OUTRO_TIME_SCALE
    } else {
        time_scale
    };
    paragon_core::gui::system::movie_record_step_dt(dt, scale)
}

/// The drive's place in each window input stream.
#[derive(Default)]
pub(super) struct Raw {
    wheel: MessageCursor<MouseWheel>,
    keys: MessageCursor<bevy::input::keyboard::KeyboardInput>,
    ime: MessageCursor<bevy::window::Ime>,
    focus: MessageCursor<bevy::window::WindowFocused>,
}

/// What the drive keeps from one frame to the next outside the world: the manager's pointer state, the viewport cache,
/// the map batches sent, and the world that stands in the app's place while the app's is lent to the movies' hooks.
#[derive(Default)]
pub(super) struct Kept {
    pointer: mouse::Pointer,
    /// The GUI system's viewport cache, made with the system (`GUISystem::GUISystem` 0x00524240) on the first frame the
    /// window has a size.
    viewport: Option<ViewportCache>,
    /// The serials of the last batches sent to the minimap and the full map (map.rs builds them, core's
    /// `update_shared_map_creatures`): each is sent once, when its movie has started.
    map_batch: (u64, u64),
    /// The empty world held in the app's place during the lend ([`Lending`]), made once.
    spare: Option<paragon_core::world::World>,
    /// Per-movie input metadata, reused each frame.
    infos: Vec<MovieInfo>,
    with_view: Vec<bool>,
    under: Vec<usize>,
    illegal: String,
    button_events: Vec<(u8, bool)>,
    typed: Vec<char>,
    records: Vec<RawKey>,
    focus_events: Vec<bool>,
    ime_messages: Vec<(Message, ResultString)>,
    dragging: Vec<usize>,
    moves: Vec<Call>,
    event_targets: Vec<std::ops::Range<usize>>,
    targets: Vec<usize>,
    /// Whether the current `GameMode::Loading` session started as an area transition, in which case the 7 HUD Ruffle
    /// players are hidden rather than closed and rebuilt (DAOLib `src/perf/fastload/Hud.cpp`).
    hud_kept_across_transition: bool,
    invokes: Vec<Invoke>,
    advances: Vec<f32>,
}

/// Movie hooks answer ActionScript synchronously and can run arbitrary NSS scripts. The drive lends them the
/// app's world during playback, then publishes the frame's input and image changes after the world is returned.
pub(super) fn drive(
    world: &mut World,
    windows: &mut QueryState<&Window, With<PrimaryWindow>>,
    mut raw: Local<Raw>,
    mut keep: Local<Kept>,
) {
    if !Lending::can_lend(world)
        || !world.contains_resource::<Assets<Image>>()
        || !world.contains_resource::<TalkAsked>()
        || !world.contains_resource::<crate::ui::hud::PointerOverGui>()
        || !world.contains_resource::<GuiTaken>()
        || !world.contains_resource::<GuiInput>()
        || !world.contains_resource::<Install>()
        || !world.contains_resource::<Talks>()
        || !world.contains_resource::<GuiCalls>()
        || !world.contains_resource::<Messages>()
        || !world.contains_resource::<crate::audio::gamesound::InterfaceSounds>()
        || !world.contains_resource::<crate::input::contexts::ContextCommands>()
        || !world.contains_resource::<crate::ui::portrait::Registered>()
        || !world.contains_resource::<SharedTree>()
        || !world.contains_resource::<Shared>()
        || !world.contains_resource::<crate::render::pillarbox::Pillarbox>()
        || !world.contains_resource::<Time<Real>>()
        || !world.contains_resource::<ButtonInput<MouseButton>>()
        || !world.contains_resource::<ButtonInput<KeyCode>>()
        || !world.contains_resource::<BevyMessages<MouseWheel>>()
        || !world.contains_resource::<BevyMessages<bevy::input::keyboard::KeyboardInput>>()
        || !world.contains_resource::<BevyMessages<bevy::window::WindowFocused>>()
        || !world.contains_resource::<BevyMessages<bevy::window::Ime>>()
        || world.get_non_send::<Lend>().is_none()
        || world.get_non_send::<Movies>().is_none()
    {
        return;
    }
    let mut movies = std::mem::take(&mut *world.non_send_mut::<Movies>());
    drive_movies(world, windows, &mut raw, &mut keep, &mut movies);
    *world.non_send_mut::<Movies>() = movies;
}

fn update_hud_kept_across_transition(
    kept: &mut bool,
    mode: Option<paragon_core::gui::GameMode>,
    load_kind: Option<paragon_core::gui::mode_effects::LoadKind>,
) {
    use paragon_core::gui::GameMode;
    use paragon_core::gui::mode_effects::LoadKind;
    if mode != Some(GameMode::Loading) {
        *kept = false;
        return;
    }
    match load_kind {
        Some(LoadKind::AreaTransition | LoadKind::AreaListSwap | LoadKind::LightLoading) => *kept = true,
        Some(LoadKind::GameLoad | LoadKind::NewGame) => *kept = false,
        Some(LoadKind::AreaLoadSteps | LoadKind::Save) | None => {}
    }
}

fn drive_movies(
    world: &mut World,
    windows: &mut QueryState<&Window, With<PrimaryWindow>>,
    raw: &mut Raw,
    keep: &mut Kept,
    movies: &mut Movies,
) {
    let trace_mouse = crate::settings::Settings::in_world(world).gui.trace_mouse;
    let mode = world
        .get_resource::<paragon_core::game_modes::game_mode_controller::GameModeController>()
        .map(paragon_core::game_modes::game_mode_controller::GameModeController::mode);
    let ui = world.resource::<paragon_core::gui::Interface>();
    update_hud_kept_across_transition(&mut keep.hud_kept_across_transition, mode, ui.load_kind());
    let hud_was_closed = ui.hud_closed && !keep.hud_kept_across_transition;
    // The lists and `GUI.SelectedChar` set to what the views now hold, once a frame before any movie's observers look
    // (the tree's lists.rs): what changed tells the observers on its way.
    {
        let _span = bevy::log::info_span!("gui file_lists").entered();
        world.resource::<SharedTree>().lock().file_lists();
    }
    // The party member whose portrait a left click landed on: the portrait's rollover wrote its id to
    // `GameModeExplore.GUITargetedPlayer` (Portrait.as:69-82), which the engine reads as the cursor's target; the click
    // selects it (Party::Select, Shift adds).
    let mut portrait_clicked: Option<u32> = None;
    let mut talk_asked: Option<u32> = None;
    let mut taken = world.resource_mut::<GuiTaken>();
    if taken.0 {
        taken.0 = false;
    }
    let render_res = world
        .get_resource::<crate::render::render_scale::RenderResolution>()
        .copied();
    let windows = windows.query(world);
    let Ok(window) = windows.single() else {
        return;
    };
    let size = render_res.map_or_else(
        || (window.physical_width(), window.physical_height()),
        |res| res.effective_size(window),
    );
    if size.0 == 0 || size.1 == 0 {
        // A minimised window drives no movie: the floaty layer waits with it (floaty.rs stops at `floaty_ready`)
        // rather than gathering every frame's lists for the movie to take all at once when the window comes back (#617).
        world.resource::<SharedTree>().lock().floaty_ready = false;
        return;
    }
    // ResizeView uses the interface's rectangle. The data the movies observe stays the window's.
    let (view_x, view) = world.resource::<crate::render::pillarbox::Pillarbox>().interface(size);
    let ui_scale = world
        .get_resource::<paragon_plugin::gui::UiScale>()
        .copied()
        .unwrap_or_default();
    let ui_scale_factor = ui_scale.factor_for(view);
    let smooth_bitmaps = ui_scale.auto || (ui_scale_factor - 1.0).abs() > 1e-4;
    let delta = world.resource::<Time<Real>>().delta_secs();
    // After a long frame the interface's animation runs slower than real time rather than jumping.
    let dt = delta.min(GUI_FRAME_STEP_LIMIT);
    // The pointer: the window's, or what the remote control set (a test with no window to point at), in the interface's
    // rectangle (`MouseToViewport` 0x00510850); outside it, or with the pointer out of the window, there is none.
    let raw_pointer = world
        .resource::<GuiInput>()
        .cursor
        .or_else(|| {
            window
                .physical_cursor_position()
                .map(|c| (f64::from(c.x), f64::from(c.y)))
        })
        .map(|pos| render_res.map_or(pos, |res| res.window_to_render_pos(window, pos)));
    let viewport = Viewport {
        enabled: true,
        left: view_x as i32,
        top: 0,
        width: view.0 as i32,
        height: view.1 as i32,
    };
    let at = raw_pointer.map_or(pointer::OUTSIDE, |(x, y)| {
        pointer::mouse_to_viewport((x as i32, y as i32), Some(viewport))
    });
    let cursor = (at != pointer::OUTSIDE).then_some((f64::from(at.0), f64::from(at.1)));
    // `HasViewportChanged` 0x00523A80: the screen's rectangle or the fullscreen flag differs from the last frame's.
    // The screen's rectangle is the back buffer's, the window's (`GUIManager::GetScreenRect` 0x00522BB0).
    let screen_rect = [0, 0, size.0 as i32, size.1 as i32];
    let viewport_changed = keep
        .viewport
        .get_or_insert_with(|| ViewportCache::gui_system(screen_rect))
        .changed(screen_rect, window.mode != bevy::window::WindowMode::Windowed);
    let input::WindowInput {
        notches,
        pointer_buttons,
        remote_down,
        remote_focus,
        shift,
        layout,
        mut taken,
    } = input::read(world, raw, keep);
    let Kept {
        button_events,
        typed,
        records,
        focus_events,
        ime_messages,
        ..
    } = keep;
    let tree = world.resource::<SharedTree>().clone();
    let shared = world.resource::<Shared>().clone();
    let lend = world.non_send::<Lend>().clone();
    let sounds = world.resource::<crate::audio::gamesound::InterfaceSounds>().clone();
    let scaleform = world.get_resource::<paragon_plugin::gui::ModScaleform>().cloned();
    // Flush mod sound requests into Paragon's real interface sound system.
    if let Some(sf) = &scaleform {
        for req in sf.drain_sounds() {
            match req {
                paragon_plugin::gui::ModSoundRequest::GuiSound { row, column } => sounds.push(row, &column),
                paragon_plugin::gui::ModSoundRequest::Event(path) => sounds.event(&path),
            }
        }
    }
    let ready = shared.0.device.lock().unwrap().is_some();
    let (suppress_pause_indicator, mod_hide_hud) = world
        .get_resource::<paragon_plugin::hooks::ModHudOverrides>()
        .map_or((false, false), |o| {
            (o.is_pause_indicator_suppressed(), o.is_hud_hidden())
        });
    let screenshot_suppressed = scaleform
        .as_ref()
        .is_some_and(paragon_plugin::gui::ModScaleform::is_screenshot_suppressed);
    let mod_movie_open = |m: &crate::ui::gui::movies::Movie| -> Option<bool> {
        let spec = m.mod_movie.as_ref()?;
        let vis = scaleform.as_ref().is_some_and(|sf| sf.is_movie_visible(&m.name));
        let hidden_by_hud = mod_hide_hud && spec.is_hud;
        let hidden_by_shot = screenshot_suppressed && spec.hide_in_screenshots;
        Some(vis && !hidden_by_hud && !hidden_by_shot)
    };
    // The front screen: the last of the movies up that is not one of the HUD's; the message box's while one is up, and
    // never the popup layer's with none (its scene is up the whole run, core's `client_initialize_scenes`).
    let popup = tree.lock().popup;
    let popup_layer = paragon_core::gui::full_screen::Screen::PopupLayer.movie();
    let front = if popup {
        movies.list.iter().position(|m| m.name == popup_layer)
    } else {
        let t = tree.lock();
        movies.list.iter().rposition(|m| {
            let is_hud = HUD.contains(&m.name.as_str()) || m.mod_movie.is_some();
            let open = mod_movie_open(m).unwrap_or_else(|| t.screen_open(&m.name));
            !is_hud && m.name != popup_layer && open
        })
    };
    // Snapshot before movie callbacks can change it, retaining the string's capacity across frames.
    let illegal = &mut keep.illegal;
    illegal.clone_from(&tree.lock().illegal);
    // `ScaleformManager::Update` 0x00516760: the keys go to the movie in front under the pointer as it stood at the
    // last update, then the moves (`SendMouseMoves` 0x00515680), then the movies are stepped.
    let keys_to = keep.pointer.front();
    let infos = &mut keep.infos;
    infos.clear();
    infos.extend(movies.list.iter().map(|m| MovieInfo {
        flags: pointer::scene_flags(&m.name),
        state: if m.finished {
            pointer::STATE_FINISHED
        } else if m.gui.is_some() && !m.hid {
            pointer::STATE_SHOWN
        } else {
            0
        },
    }));
    // `MoviesUnderPoint` 0x00515560: the movies whose view has a visible shape at the point, in the list's order.
    let under = &mut keep.under;
    under.clear();
    if cursor.is_some() {
        let _span = bevy::log::info_span!("gui hit_test").entered();
        let with_view = &mut keep.with_view;
        with_view.clear();
        {
            let t = tree.lock();
            with_view.extend(movies.list.iter().map(|m| {
                let open = if let Some(mod_open) = mod_movie_open(m) {
                    mod_open
                } else {
                    let hidden_by_hud = mod_hide_hud && HUD.contains(&m.name.as_str());
                    !hidden_by_hud && t.screen_open(&m.name)
                };
                !m.hid && open && m.gui.as_ref().is_some_and(Gui::is_ready)
            }));
        }
        // The view's HitTest (CALL at 0x00515621): the bridge's `daoHit` is the visible-shapes kind.
        // Cache per movie when cursor `at` is unchanged and `!gui.needs_render()`.
        paragon_core::gui::system::movies_under_point(at, with_view, under, |i, (x, y), _kind| {
            let movie = &mut movies.list[i];
            let Some(gui) = movie.gui.as_mut() else {
                return false;
            };
            if let Some((cached_at, cached_hit)) = movie.last_hit
                && cached_at == at
                && !gui.needs_render()
            {
                return cached_hit;
            }
            let hit = gui.hit_test(x, y);
            movie.last_hit = Some((at, hit));
            hit
        });
    }
    // `Input::IsDown` of the three mouse inputs (0x36 left, 0x37 middle, 0x38 right).
    let [left, right, middle] = pointer_buttons;
    let [remote_left, remote_right, remote_middle] = remote_down;
    let buttons = [left || remote_left, middle || remote_middle, right || remote_right];
    // The manager's drag list (`StartDragging` 0x005159A0 adds Tooltips, `StopDragging` 0x005129F0 removes it): a movie
    // that joins has the capture's buttons brought to the input's first (0x00515A33).
    let dragging = &mut keep.dragging;
    dragging.clear();
    if tree.lock().drag.active {
        dragging.extend(
            movies
                .list
                .iter()
                .enumerate()
                .filter(|(_, m)| m.name == "tooltips")
                .map(|(i, _)| i),
        );
    }
    let moves = &mut keep.moves;
    keep.pointer.moves(at, under, infos, buttons, dragging, moves);
    for (i, m) in movies.list.iter_mut().enumerate() {
        m.over = keep.pointer.hits.contains(&i);
    }
    // Snapshot button targets before stepping any movie. Closing a movie later can change the pointer's lists.
    let event_targets = &mut keep.event_targets;
    let targets = &mut keep.targets;
    event_targets.clear();
    targets.clear();
    if cursor.is_some() {
        event_targets.extend(
            button_events
                .iter()
                .map(|&(_, down)| keep.pointer.targets(down, targets)),
        );
    }
    // The full-screen scenes closed since the last frame (`CloseScene` 0x00606650 → `GUISystem::CloseScreen`
    // 0x00523FF0): each movie is told below; a scene whose movie is not played has nothing to tell.
    let closed = tree.lock().full_screens.take_closed();
    // The external drag's begin and end (`StartDraggingMessage` 0x0060F3D0, `StopDraggingMessage` 0x0060F5E0) are
    // settled with the movie in front now: the last movie the pointer is over.
    {
        let mut t = tree.lock();
        if t.drag.beginning || t.drag.ending {
            let front = movies
                .list
                .iter()
                .rfind(|m| m.gui.is_some() && m.over)
                .map(|m| m.name.clone());
            t.drag.settle(front);
        }
    }
    // The loading task is the loading screen up while the engine is still in `GameMode::Loading`. Once loading
    // finishes and the load screen is only waiting out `CALM_FRAMES` behind the world-hiding cover (`load_town` /
    // `load_light`), HUD and cutscene movies wake up and settle (minimap texture swap, letterbox bars) off-screen
    // while only `FLAG_LOADING` movies composite over the black cover so HUD elements never flash over black.
    let (loading_task, loading_cover) = {
        let t = tree.lock();
        let up = t.loading_up && !t.loading_outro;
        (
            up && t.game_mode == paragon_core::gui::GameMode::Loading,
            up && !t.loading_map,
        )
    };
    let mod_invokes = scaleform
        .as_ref()
        .map_or_default(paragon_plugin::gui::ModScaleform::drain_invokes);
    // From here to the end of the movies' step the world is theirs to answer with.
    let lending = Lending::new(&lend, world, &mut keep.spare);
    let stepped = 'step: {
        for (i, movie) in movies.list.iter_mut().enumerate() {
            let mod_visible = mod_movie_open(movie);
            match movie.scene(
                &closed,
                &tree,
                &shared,
                i,
                at,
                hud_was_closed,
                loading_task,
                delta,
                mod_visible,
                mod_hide_hud,
            ) {
                Scene::Open => {}
                Scene::Hidden => continue,
                Scene::Removed => {
                    // RemoveUnshownMovies (0x00515320) lets the destroyed movie go.
                    keep.pointer.forget(i);
                    continue;
                }
            }
            let failed = movie.gui.is_none() && movie.started;
            let asked = create_movie_view(movie.gui.is_some(), failed, ready);
            if asked == MovieView::NoManager {
                break 'step false;
            }
            if asked == MovieView::Made {
                let Some(device) = shared.0.device.lock().unwrap().clone() else {
                    break 'step false;
                };
                let create = movie_view::CreateView {
                    lend: &lend,
                    tree: &tree,
                    shared: &shared,
                    sounds: &sounds,
                    scaleform: scaleform.as_ref(),
                    view,
                    scale_factor: ui_scale_factor,
                    smooth_bitmaps,
                };
                if !create.make(movie, i, device) {
                    continue;
                }
            }
            let Some(gui) = movie.gui.as_mut() else { continue };
            movie.elapsed += dt;
            // The remote control at the window is the movie's focus, whatever the system's (`GuiInput::attend`):
            // SetFocus (type 8, the one event `HandleEvent` 0x009503F0 takes of an unfocused movie) where the window's
            // KillFocus took the flag, before the frame's moves and input.
            if remote_focus && !gui.focused() {
                gui.set_focus(true);
            }
            // The manager's moves for this movie (`SendMouseMoves`), before it is stepped as the update does
            // (0x00516760).
            if gui.is_ready() {
                for call in moves.iter() {
                    if let Call::Move { movie: m, to } = call
                        && *m == i
                    {
                        gui.mouse_move(f64::from(to.0), f64::from(to.1));
                    }
                }
            }
            // `MovieRecord::Step` 0x0051ADA0 and `DeliverTokens` 0x00519B00: while the loading task runs only the
            // loading movies are stepped and given their tokens.
            let runs = pointer::runs_in_load(loading_task, pointer::scene_flags(&movie.name));
            if runs {
                let _span = bevy::log::info_span!("gui tick").entered();
                // The movie's advance is the dt times its time scale (`MovieRecord::Step`'s `FMUL` of +0x30,
                // 0x0051AE26), accelerated during `load_town`'s Outro fade.
                let scaled = movie_step_dt(&movie.name, movie.outro_played, dt, *movie.time_scale.lock().unwrap());
                let total_ms = f64::from(scaled) * f64::from(paragon_core::ai::ai_slice::MS_PER_SECOND);
                if movie.outro_played {
                    if !outro_waiting_to_be_stopped(gui, true) {
                        tick_until_stopped(total_ms, OUTRO_STEP_SLICE_MS, |slice_ms| {
                            gui.tick(slice_ms);
                            outro_waiting_to_be_stopped(gui, true)
                        });
                    }
                } else {
                    gui.tick(total_ms);
                }
                // The steps its `AdvanceFrame`s asked for (the view's `Advance`, 0x0051CD11), each by its own time.
                std::mem::swap(&mut keep.advances, &mut *movie.advances.lock().unwrap());
                for dt in keep.advances.drain(..) {
                    if outro_waiting_to_be_stopped(gui, movie.outro_played) {
                        continue;
                    }
                    gui.tick(f64::from(dt) * f64::from(paragon_core::ai::ai_slice::MS_PER_SECOND));
                }
            }
            if !gui.is_ready() {
                continue;
            }
            // The page's paperdoll, given its movie as the engine gives it (0x007BC600 -> 0x0051A5D0): the movie's
            // picture `paperdoll` is the figure's render target, before the movie's first frame is drawn
            // (gui::paperdoll.rs).
            if !movie.picture_bound {
                movie.picture_bound = true;
                if PAPERDOLL_ART.iter().any(|(m, _)| *m == movie.name)
                    && ready
                    && let Some(texture) = lend
                        .with(|lent| {
                            let desired =
                                crate::ui::portrait::scaled_figure_size(crate::ui::paperdoll::SIZE, ui_scale_factor);
                            lent.world
                                .ecs()
                                .get_resource::<crate::ui::paperdoll::FigureTarget>()
                                .and_then(|target| {
                                    let device = shared.0.device.lock().unwrap();
                                    device
                                        .as_ref()
                                        .map(|device| target.texture_for(&device.device, desired))
                                })
                        })
                        .flatten()
                    && !gui.bind_bitmap(crate::ui::paperdoll::PICTURE, texture)
                {
                    warn!(
                        "gui {}: no picture {} for the paperdoll",
                        movie.name,
                        crate::ui::paperdoll::PICTURE
                    );
                }
            }
            // The window or UI scale changed: resize the view and re-run movie layouts immediately.
            let scale_updated = (movie.scale - ui_scale_factor).abs() > 1e-4;
            let view_updated = movie.size != view || scale_updated || viewport_changed;
            if view_updated {
                gui.resize_with_scale(view, ui_scale_factor);
                movie.size = view;
                movie.scale = ui_scale_factor;
                movie.last_hit = None;
                update_movie_layouts(&movie.name, gui, &tree);
            }
            let just_started = !movie.started;
            if just_started {
                movie.started = true;
                if movie.name == "minimap" {
                    keep.map_batch.0 = 0;
                } else if movie.name == "map" {
                    keep.map_batch.1 = 0;
                }
                // PARAGON_GUI_TRACE_MOUSE: each mouse event the movie is sent, and what it lands on, in the log.
                if trace_mouse {
                    gui.set_variable("_global.daoTrace", ExternalValue::Bool(true));
                }
                // As the engine shows a screen: `_root.StartSceneFromGame()` (the movie asks for its platform, sets
                // `GUISystem.RunningInGame` and begins), then the layouts, against the stage's size. `GUIScene::OnShow`
                // (0x00A55820) plays the interface sound row 2, "Click" (the book opening), for a scene whose `b` has
                // bit 2 (the test at 0x00A55883): `pointer::scene_b`, the character record, the journal, the map, the
                // store and the skills' and spells' `abilities` (b = 10), the saving screen (b = 6) and the achievement
                // popup (b = 2). Closing a screen resets `started`, so it is every show of the scene, as the exe's.
                if paragon_core::gui::scenes::gui_scene_on_show(pointer::scene_b(&movie.name)).click {
                    sounds.push(
                        paragon_core::gui::scenes::SCENE_SHOW_SOUND_ROW,
                        paragon_core::gui::scenes::SCENE_SHOW_SOUND,
                    );
                }
                gui.invoke("_root", "StartSceneFromGame", &[]);
                update_movie_layouts(&movie.name, gui, &tree);
                // Load any mod child SWFs configured via `ModScaleform::load_into` into `_root.<clip_name>`.
                if let Some(sf) = &scaleform {
                    for (idx, child) in sf.child_loads_for(&movie.name).into_iter().enumerate() {
                        gui.invoke(
                            "_root",
                            "createEmptyMovieClip",
                            &[
                                ExternalValue::String(child.clip_name.clone()),
                                ExternalValue::Number(9900.0 + idx as f64),
                            ],
                        );
                        gui.invoke(
                            &format!("_root.{}", child.clip_name),
                            "loadMovie",
                            &[ExternalValue::String(child.swf_name)],
                        );
                    }
                }
            }
            // Deliver any mod-queued ActionScript invocations targeting this movie.
            for call in mod_invokes.iter().filter(|c| c.movie == movie.name) {
                let args: Vec<ExternalValue> = call
                    .args
                    .iter()
                    .cloned()
                    .map(crate::ui::gui::hook::scaleform_to_external)
                    .collect();
                gui.invoke(&call.target, &call.method, &args);
            }
            let outro_done = advance_outro(gui, &movie.name, &mut movie.outro_played, &tree);
            // Enforce host-owned visibility overrides live (read-only when already hidden; self-heals if Flash
            // places or recreates the clip on a later frame).
            if let Some((_, path)) = PAPERDOLL_ART.iter().find(|(m, _)| *m == movie.name) {
                gui.enforce_variable(path, ExternalValue::Bool(false));
            }
            // The data the movie observes, delivered as the engine delivers it.
            tree.lock().resolution = size;
            // `Conversation.HandleResponseSelection` sets `m_bPlayingLineOutro = true` while fading out the chosen
            // line, and `Conversation.as` only clears it on the `!HasResponses()` branch of `ShowResponses(true)`.
            // When replies are hidden during an NPC line (`ready = false` -> `ShowResponses(false)` -> early return)
            // and then offered again (`ready = true`, `!responses.is_empty()`), `m_bPlayingLineOutro` stays `true`,
            // causing `InitBackground` to skip updating `ResponseBackground_mc` (leaving the gradient hidden behind
            // 3+ choices after any turn with <= 2 choices). Clear the stale outro latch right before delivering a new
            // offered response batch so `UpdateResponses()` runs `InitBackground` normally.
            if runs && should_clear_conversation_line_outro(&movie.name, tree.lock().conversation.as_ref()) {
                gui.enforce_variable("Conversation.m_bPlayingLineOutro", ExternalValue::Bool(false));
            }
            // (The tree is locked once per observer scan and released before callbacks ask the hook for more.)
            if runs {
                let _span = bevy::log::info_span!("gui pump_tokens").entered();
                gui.pump_tokens(delta, || tree.lock(), |t, path| t.walk(path));
                if just_started && is_loading_cover_movie(&movie.name) {
                    for _ in 0..LOAD_INTRO_WARMUP_STEPS {
                        gui.tick(LOAD_INTRO_STEP_MS);
                    }
                    gui.pump_tokens(0.0, || tree.lock(), |t, path| t.walk(path));
                }
            }
            {
                let _span = match movie.name.as_str() {
                    "floatylayer" => bevy::log::info_span!("gui deliver:floatylayer").entered(),
                    "minimap" => bevy::log::info_span!("gui deliver:minimap").entered(),
                    "map" => bevy::log::info_span!("gui deliver:map").entered(),
                    _ => bevy::log::info_span!("gui deliver:other").entered(),
                };
                updates::deliver(
                    &movie.name,
                    movie.started,
                    gui,
                    &tree,
                    &mut keep.map_batch,
                    suppress_pause_indicator,
                );
            }
            // The engine's calls into this movie (`InvokeCallbackMessage`, the message box's buttons, a screen's show).
            {
                let mut t = tree.lock();
                for row in t.gui_sounds.drain(..) {
                    sounds.push(row, "Click");
                }
                keep.invokes
                    .extend(t.invokes.extract_if(.., |call| call.movie == movie.name));
            }
            let stopped = keep.invokes.iter().any(Invoke::is_stop_movie);
            for call in keep.invokes.drain(..) {
                if call.is_stop_movie() {
                    continue;
                }
                let args = call.argument.map(ExternalValue::String);
                gui.invoke(&call.object, &call.method, args.as_slice());
            }
            if stopped {
                stop_movie(movie, at);
            }
            let Some(gui) = movie.gui.as_mut() else { continue };
            input::external_drag(&tree, &movie.name, gui, cursor);
            // The pointer is the movie's whenever the manager's frame step (`SendMouseMoves`, above) gave it a move; a
            // press, a release or a turn of the wheel is the engine's own event, sent at the point where the movie
            // takes it.
            let live = cursor;
            if let Some((x, y)) = live
                && (!button_events.is_empty() || notches != 0.0)
            {
                for (&(id, down), range) in button_events.iter().zip(event_targets.iter()) {
                    let slot = usize::from(id);
                    // The front, the drag list's other movies (0x0051243C, 0x00512573, 0x0051258A) and the capture
                    // other than the front (0x0051245F, 0x005125AB); a release outside the viewport goes to none
                    // (0x005124E4).
                    if !targets[range.clone()].contains(&i) {
                        continue;
                    }
                    gui.mouse_move(x, y);
                    if down {
                        // The engine's: a second press near the first within 0.4 s is a double click, button + 4.
                        let double = movie.last_press[slot].is_some_and(|(at, (px, py))| {
                            movie.elapsed - at < 0.4 && (x - px).abs() < 4.0 && (y - py).abs() < 4.0
                        });
                        movie.double[slot] = double;
                        movie.last_press[slot] = (!double).then_some((movie.elapsed, (x, y)));
                        // Whether the interface or the world takes the click: the topmost thing of the movie that takes
                        // the mouse is under it.
                        let over = gui.over();
                        debug!(
                            "gui {}: press {id} at {x:.0},{y:.0}: {}",
                            movie.name,
                            if over { "taken" } else { "not taken" }
                        );
                        taken.0 |= over;
                        if let Some(took) = taken.1.get_mut(slot) {
                            *took |= over;
                        }
                        if id == 1 && taken.0 {
                            talk_asked = tree
                                .lock()
                                .written
                                .get("GameModeExplore.GUITargetedPlayer")
                                .and_then(|v| v.trim().parse::<u32>().ok())
                                .filter(|&c| c != 0 && c != u32::MAX);
                        }
                        if id == 0 && taken.0 {
                            portrait_clicked = tree
                                .lock()
                                .written
                                .get("GameModeExplore.GUITargetedPlayer")
                                .and_then(|v| v.trim().parse::<u32>().ok())
                                .filter(|&c| c != 0 && c != u32::MAX);
                        }
                        // Left goes to Ruffle's own hit areas (the movies' `onPress`), the listeners are told by the
                        // engine's event for every button.
                        if id == 0 {
                            gui.mouse_button(x, y, 0, true);
                        }
                        gui.mouse_event("onMouseDown", if double { id + 4 } else { id });
                        movie.held[slot] = true;
                    }
                    if !down {
                        button_up(gui, &mut movie.held, &mut movie.double, id, x, y);
                    }
                }
                // The wheel goes to the front screen only, the HUD's movies are not it.
                if front == Some(i) && notches != 0.0 {
                    gui.mouse_move(x, y);
                    gui.mouse_wheel(f64::from(notches) * 3.0);
                }
            }
            // `SyncButtons` on the capture, brought to the input's buttons (`SendMouseMoves`' last step).
            for call in moves.iter() {
                if let Call::Sync { movie: m, down } = call
                    && *m == i
                {
                    sync_buttons(
                        gui,
                        &mut movie.held,
                        &mut movie.double,
                        *down,
                        cursor.unwrap_or((0.0, 0.0)),
                    );
                }
            }
            for &focused in focus_events.iter() {
                gui.set_focus(focused);
            }
            // The keys and the typed characters go to the movie in front under the pointer (`SendKeysAndText`
            // 0x00514C90).
            if keys_to == Some(i) {
                for (message, result) in ime_messages.drain(..) {
                    gui.ime(message, layout, result);
                }
                for c in keys::typed_characters(typed, illegal) {
                    gui.text_input(c);
                }
                for event in keys::key_events(records) {
                    gui.key(event);
                }
            }
            for line in gui.take_traces() {
                debug!("gui {} trace: {line}", movie.name);
            }
            if !outro_done && drawn_in_loading(&movie.name, loading_task, loading_cover) {
                movie.draw(&shared, i, view_updated);
            } else {
                shared.0.frames.lock().unwrap()[i] = None;
            }
        }
        true
    };
    drop(lending);
    ime_messages.clear();
    world.resource_mut::<GuiTaken>().set_if_neq(taken);
    sync_movie_textures(world, movies, &shared, view, loading_task, loading_cover);
    if stepped {
        updates::publish(
            world,
            &tree,
            movies,
            keep,
            updates::FrameResult {
                at,
                shift,
                portrait_clicked,
                talk_asked,
            },
        );
    }
}

/// Lazily allocates a full-window copy-target `Image` only for movies that are actively rendered via UI nodes
/// (`!frame.on && gui.is_some() && !hid`), resizing when `view` changes, and releases every other movie's `Image`
/// back to the shared 1×1 transparent placeholder (freeing VRAM).
fn sync_movie_textures(
    world: &mut World,
    movies: &mut Movies,
    shared: &Shared,
    view: (u32, u32),
    loading_task: bool,
    loading_cover: bool,
) {
    let over = shared.0.layers.is_on();
    let placeholder = {
        let mut images = world.resource_mut::<Assets<Image>>();
        movies.placeholder(&mut images)
    };
    let mut frames = shared.0.frames.lock().unwrap();
    for (i, movie) in movies.list.iter_mut().enumerate() {
        let want_texture = !over && movie.gui.is_some() && !movie.hid;
        if want_texture {
            let needs_alloc = movie.image.as_ref().is_none_or(|handle| {
                world
                    .resource::<Assets<Image>>()
                    .get(handle)
                    .is_none_or(|img| (img.width(), img.height()) != view)
            });
            if needs_alloc {
                let old = movie.image.take();
                let new_handle = {
                    let mut images = world.resource_mut::<Assets<Image>>();
                    if let Some(old_handle) = old {
                        images.remove(old_handle.id());
                    }
                    images.add(blank_image(view))
                };
                if let Some(mut node) = world.get_mut::<ImageNode>(movie.node) {
                    node.image = new_handle.clone();
                }
                movie.image = Some(new_handle);
            }
            let visible_in_frame = drawn_in_loading(&movie.name, loading_task, loading_cover);
            if visible_in_frame
                && let Some(handle) = &movie.image
                && let Some(gui) = movie.gui.as_mut()
                && let Some(slot) = frames.get_mut(i)
                && slot.as_ref().is_none_or(|(_, id)| *id != handle.id())
            {
                *slot = gui.texture().map(|texture| (texture, handle.id()));
            }
        } else if let Some(old_handle) = movie.image.take() {
            if let Some(mut node) = world.get_mut::<ImageNode>(movie.node) {
                node.image = placeholder.clone();
            }
            world.resource_mut::<Assets<Image>>().remove(old_handle.id());
            if let Some(slot) = frames.get_mut(i) {
                *slot = None;
            }
        }
    }
}

mod mouse {
    use super::{Call, MovieInfo, pointer};
    use std::ops::Range;

    /// The movie host's hit, drag and capture lists. Reuse the two hit buffers as the old and new lists swap roles.
    #[derive(Default)]
    pub(super) struct Pointer {
        pub(super) hits: Vec<usize>,
        pub(super) capture: Option<usize>,
        drag: Vec<usize>,
    }

    impl Pointer {
        pub(super) fn front(&self) -> Option<usize> {
            self.hits.last().copied()
        }

        pub(super) fn over_interface(&self, active: bool) -> bool {
            active && (!self.hits.is_empty() || self.capture.is_some())
        }

        pub(super) fn forget(&mut self, movie: usize) {
            self.hits.retain(|&m| m != movie);
            self.drag.retain(|&m| m != movie);
            if self.capture == Some(movie) {
                self.capture = None;
            }
        }

        /// DispatchMouseDown / DispatchMouseUp: front first, then the drag list and previous capture without the front.
        pub(super) fn targets(&mut self, down: bool, out: &mut Vec<usize>) -> Range<usize> {
            let start = out.len();
            let front = self.front();
            out.extend(front);
            out.extend(self.drag.iter().copied().filter(|&m| Some(m) != front));
            out.extend(self.capture.filter(|&m| Some(m) != front));
            if down && front.is_some() {
                self.capture = front;
            }
            start..out.len()
        }

        /// StartDragging (0x005159A0) followed by SendMouseMoves (0x00515680), writing into the frame's call buffer.
        pub(super) fn moves(
            &mut self,
            at: (i32, i32),
            under: &mut Vec<usize>,
            infos: &[MovieInfo],
            buttons: [bool; 3],
            dragging: &mut Vec<usize>,
            out: &mut Vec<Call>,
        ) {
            out.clear();
            if let Some(movie) = self.capture {
                out.extend(
                    dragging
                        .iter()
                        .filter(|m| !self.drag.contains(m))
                        .map(|_| Call::Sync { movie, down: buttons }),
                );
            }
            std::mem::swap(&mut self.drag, dragging);
            let state = |movie| infos.get(movie).map_or(0, |info: &MovieInfo| info.state);
            let movement = |movie, inside| Call::Move {
                movie,
                to: pointer::mouse_move_target(at, inside, state(movie)),
            };
            if at == pointer::OUTSIDE {
                out.extend(self.hits.drain(..).map(|movie| movement(movie, false)));
                return;
            }
            out.extend(
                self.hits
                    .iter()
                    .filter(|m| !under.contains(m))
                    .map(|&m| movement(m, false)),
            );
            std::mem::swap(&mut self.hits, under);
            let mut blocked = false;
            for &movie in self.hits.iter().rev() {
                out.push(movement(movie, !blocked));
                blocked |= infos
                    .get(movie)
                    .is_some_and(|info| info.flags & pointer::FLAG_MODAL != 0);
            }
            out.extend(self.drag.iter().map(|&movie| movement(movie, true)));
            if let Some(movie) = self.capture
                && state(movie) == pointer::STATE_SHOWN
            {
                out.push(movement(movie, true));
                out.push(Call::Sync { movie, down: buttons });
                if !buttons.contains(&true) {
                    self.capture = None;
                }
            }
        }
    }
}

fn update_movie_layouts(movie_name: &str, gui: &mut paragon_gui::player::Gui, tree: &SharedTree) {
    gui.invoke("MovieUtils", "UpdateAllLayouts", &[]);
    // `portraits.gfx` attaches `Behaviour.AlignedLayout` to `SelectAllToggle_mc` and
    // `HoldPositionToggle_mc` with their authored 4-portrait `VOffset` (397), whereas
    // `Portraits.UpdateVisibleMemberCount` only sets their `_y` directly. Re-run it after
    // `UpdateAllLayouts` so resizes, UI-scale changes, and restarts keep the party toggle
    // buttons tucked right under the last visible portrait.
    if movie_name == "portraits" && !tree.lock().members.is_empty() {
        gui.invoke("Portraits.cm_mcPortraits", "UpdateVisibleMemberCount", &[]);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        LOAD_INTRO_STEP_MS, LOAD_OUTRO_TIME_SCALE, OUTRO_STEP_SLICE_MS, drawn_in_loading, is_loading_cover_movie,
        movie_step_dt, should_clear_conversation_line_outro, tick_until_stopped, update_hud_kept_across_transition,
    };
    use paragon_core::gui::GameMode;
    use paragon_core::gui::mode_effects::LoadKind;
    use paragon_core::gui::views::ConversationView;

    #[test]
    fn conversation_line_outro_clears_only_when_offered_responses_are_ready() {
        let mut view = ConversationView::default();
        assert!(!should_clear_conversation_line_outro("conversation", None));
        assert!(!should_clear_conversation_line_outro("conversation", Some(&view)));
        view.ready = true;
        assert!(!should_clear_conversation_line_outro("conversation", Some(&view)));
        view.responses.push(("Ask about magic".into(), 0));
        assert!(should_clear_conversation_line_outro("conversation", Some(&view)));
        assert!(!should_clear_conversation_line_outro("portraits", Some(&view)));
        view.ready = false;
        assert!(!should_clear_conversation_line_outro("conversation", Some(&view)));
    }

    #[test]
    fn load_town_outro_steps_at_accelerated_speed_only_during_outro() {
        assert!((movie_step_dt("load_town", false, 0.016, 1.0) - 0.016).abs() < 1e-6);
        assert!((movie_step_dt("load_town", true, 0.016, 1.0) - 0.016 * LOAD_OUTRO_TIME_SCALE).abs() < 1e-6);
        assert!((movie_step_dt("savescreen", true, 0.016, 1.0) - 0.016).abs() < 1e-6);
        assert!(is_loading_cover_movie("load_town"));
        assert!(is_loading_cover_movie("load_light"));
        assert!(!is_loading_cover_movie("worldmap"));
    }

    #[test]
    fn tick_until_stopped_halts_immediately_on_stop_and_never_exceeds_slice() {
        // Stops after reaching a simulated final outro frame at 33.33 ms, never running a trailing wrap slice.
        let mut elapsed = 0.0;
        let mut calls = 0;
        tick_until_stopped(83.33, OUTRO_STEP_SLICE_MS, |slice| {
            assert!(slice <= OUTRO_STEP_SLICE_MS + 1e-9);
            elapsed += slice;
            calls += 1;
            elapsed >= LOAD_INTRO_STEP_MS - 1e-6
        });
        assert_eq!(calls, 2);
        assert!((elapsed - LOAD_INTRO_STEP_MS).abs() < 1e-6);

        // When not stopped, sums to the full requested duration.
        let mut total = 0.0;
        tick_until_stopped(83.33, OUTRO_STEP_SLICE_MS, |slice| {
            assert!(slice <= OUTRO_STEP_SLICE_MS + 1e-9);
            total += slice;
            false
        });
        assert!((total - 83.33).abs() < 1e-6);

        // Zero duration performs no ticks.
        let mut zero_calls = 0;
        tick_until_stopped(0.0, OUTRO_STEP_SLICE_MS, |_| {
            zero_calls += 1;
            false
        });
        assert_eq!(zero_calls, 0);
    }

    #[test]
    fn tooltips_are_suppressed_during_worldmap_loading_while_book_frame_stays_visible() {
        // Normal gameplay / worldmap browsing: everything draws.
        assert!(drawn_in_loading("tooltips", false, false));
        assert!(drawn_in_loading("worldmap", false, false));
        assert!(drawn_in_loading("bookback", false, false));
        assert!(drawn_in_loading("bookfront", false, false));

        // WorldMap travel load (`loading_task = true`, `loading_cover = false`): map + book frame stay,
        // frozen tooltips do not composite over the traveling map.
        assert!(!drawn_in_loading("tooltips", true, false));
        assert!(drawn_in_loading("worldmap", true, false));
        assert!(drawn_in_loading("bookback", true, false));
        assert!(drawn_in_loading("bookfront", true, false));

        // Full loading cover (`load_town` / `load_light`): only FLAG_LOADING movies draw.
        assert!(!drawn_in_loading("tooltips", true, true));
        assert!(!drawn_in_loading("bookback", true, true));
        assert!(drawn_in_loading("load_town", true, true));
    }

    #[test]
    fn hud_is_kept_across_area_transition_phases_and_closed_for_game_loads() {
        let mut kept = false;
        // Explore -> AreaTransition -> LightLoading -> AreaLoadSteps -> finishing (None) -> Explore.
        update_hud_kept_across_transition(&mut kept, Some(GameMode::Loading), Some(LoadKind::AreaTransition));
        assert!(kept);
        update_hud_kept_across_transition(&mut kept, Some(GameMode::Loading), Some(LoadKind::LightLoading));
        assert!(kept);
        update_hud_kept_across_transition(&mut kept, Some(GameMode::Loading), Some(LoadKind::AreaLoadSteps));
        assert!(kept);
        update_hud_kept_across_transition(&mut kept, Some(GameMode::Loading), None);
        assert!(kept);
        update_hud_kept_across_transition(&mut kept, Some(GameMode::Explore), None);
        assert!(!kept);

        // Save load and new game still close and rebuild the HUD cleanly.
        for kind in [LoadKind::GameLoad, LoadKind::NewGame] {
            update_hud_kept_across_transition(&mut kept, Some(GameMode::Loading), Some(kind));
            assert!(!kept, "{kind:?}");
            update_hud_kept_across_transition(&mut kept, Some(GameMode::Loading), Some(LoadKind::AreaLoadSteps));
            assert!(!kept, "{kind:?} load steps");
        }

        // A failed transition going to Pregame clears the flag so the HUD closes.
        update_hud_kept_across_transition(&mut kept, Some(GameMode::Loading), Some(LoadKind::AreaListSwap));
        assert!(kept);
        update_hud_kept_across_transition(&mut kept, Some(GameMode::Pregame), None);
        assert!(!kept);
    }
}
