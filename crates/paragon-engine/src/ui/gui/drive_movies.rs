//! The movies' drive each frame: the window's input given to them, their frames stepped, their calls served.

use crate::conversation::dialogue::talks::Talks;
use crate::ui::gui::lend::{Lend, Lending};
use crate::ui::gui::movies::{
    HUD, MovieView, Movies, PAPERDOLL_ART, Scene, advance_outro, blank_image, button_down, button_up,
    create_movie_view, outro_waiting_to_be_stopped, retains_dormant_variant, sync_buttons,
};
use crate::ui::gui::remote_hooks::GuiInput;
use crate::ui::gui::{GuiCalls, Messages, Shared, SharedTree};
use crate::ui::hud::GuiTaken;
use crate::world::level::Install;
use bevy::ecs::message::{MessageCursor, Messages as BevyMessages};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use paragon_core::gui::pointer::{self, Call, MovieInfo, Pointer, Viewport, ViewportCache};
use paragon_core::gui::tree::Invoke;
use paragon_gui::ime::{Message, ResultString};
use paragon_gui::keys;
use paragon_gui::keys::RawKey;
use paragon_gui::player::{ExternalValue, Gui};

mod input;
mod movie_view;
mod quickbar;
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
/// Maximum step slice while playing an outro timeline (`load_town`, `savescreen`, `load_fade`).
///
/// Half a 60 Hz Flash frame (`8.333 ms` — the highest authored frame rate across DAO's `.gfx` movies, used by
/// `load_fade.gfx` and `savescreen.gfx`) guarantees Ruffle's `Player::tick` executes at most one `run_frame()` per
/// slice even under `TickMode::ConstantRate` (`early_frame_tolerance = slice / 2`, so `1.5 * slice = 12.5 ms < 16.67 ms`).
/// That lets every outro stop on its exact final frame (`_root.WaitingToBeStopped` without `stop()`) instead of
/// wrapping to Frame 1 inside the same tick.
const OUTRO_STEP_SLICE_MS: f64 = 1000.0 / 120.0;

/// Token-observer pump and observer-batch poll cadence: matches DAO's 30 Hz Flash movie frame rate so high-FPS
/// host frames (60–240 Hz) do not redundantly walk observers or read `TokenManager` arrays between Flash frames.
pub(super) const TOKEN_PUMP_INTERVAL_SECS: f32 = 1.0 / 30.0;

/// Accumulates `delta` into `accum` and returns `Some(pump_dt)` (resetting `accum` to `0.0`) whenever token
/// observers should pump this frame: immediately when `immediate` is set or once `accum` reaches
/// [`TOKEN_PUMP_INTERVAL_SECS`], preserving exact observer delay timing across skipped sub-30 Hz frames.
pub(super) fn take_token_pump_dt(accum: &mut f32, delta: f32, immediate: bool) -> Option<f32> {
    *accum += delta;
    if immediate || *accum >= TOKEN_PUMP_INTERVAL_SECS {
        Some(std::mem::take(accum))
    } else {
        None
    }
}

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

/// Keep the game's frame delta in float through the unit conversion. Ruffle's clock takes double
/// milliseconds, including fractions, and its frame slices above are in that clock's units.
pub(super) fn movie_ms(seconds: f32) -> f64 {
    f64::from(seconds * paragon_core::ai::ai_slice::MS_PER_SECOND)
}

/// `GuiMovie::Step` (0x0051ADA0) of a movie that runs: its view advanced by the frame's `dt` times its time scale
/// (`FMUL` of +0x30, 0x0051AE26; accelerated during `load_town`'s Outro fade, A40, and sliced so the outro stops on its
/// final frame). The caller processes observer batches after the advance, once the scene has started.
/// Not here: the record's active and gate tests (the caller's `runs_in_load`), the outro's close by
/// `_root.WaitingToBeStopped` (`advance_outro`), and the movie's `AdvanceFrame` count set to 0 after the advance
/// (+0x104, 0x0051AE48), which the player's tick does: the movie's `AdvanceFrame`s are the player's, stepped inside
/// the movie's call (paragon-gui's `daoAdvanceFrame`).
fn step(gui: &mut Gui, name: &str, outro_played: bool, time_scale: f32, dt: f32) {
    let scaled = movie_step_dt(name, outro_played, dt, time_scale);
    let total_ms = movie_ms(scaled);
    if outro_played {
        if !outro_waiting_to_be_stopped(gui, true) {
            tick_until_stopped(total_ms, OUTRO_STEP_SLICE_MS, |slice_ms| {
                gui.tick(slice_ms);
                outro_waiting_to_be_stopped(gui, true)
            });
        }
    } else {
        gui.tick(total_ms);
    }
}

fn is_loading_cover_movie(name: &str) -> bool {
    matches!(name, "load_town" | "load_light")
}

/// Whether `movie` may composite on screen while a loading task or world-hiding loading cover is active.
///
/// While `loading_task` (`GameMode::Loading`) runs, non-`FLAG_LOADING` movies are frozen (`runs_in_load == false`:
/// neither ticked nor delivered token updates). For `worldmap` travel (`loading_cover == false`), `bookback` and
/// `bookfront` keep framing the map, whereas `tooltips` must not composite a frozen pre-travel hover tooltip over it.
/// Improvement over the exe: the load task draws every movie (`UpdateAndRenderLoadingGUITask::Execute` 0x00528940,
/// `DrawGuiMovies`), so the game keeps a pin's tooltip that `WorldMap.as` left up over the travel (core's
/// `clear_active_tooltips`).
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
    messages: MessageCursor<crate::input::KeyMessage>,
    keys: MessageCursor<bevy::input::keyboard::KeyboardInput>,
    ime: MessageCursor<bevy::window::Ime>,
    focus: MessageCursor<bevy::window::WindowFocused>,
}

/// What the drive keeps from one frame to the next outside the world: the manager's pointer state, the viewport cache,
/// the map batches sent, and the world that stands in the app's place while the app's is lent to the movies' hooks.
#[derive(Default)]
pub(super) struct Kept {
    pointer: Pointer,
    quickbar: quickbar::Hover,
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
    /// The game's input's cursor messages of the frame, in order.
    cursor: Vec<input::Cursor>,
    /// The movies shown with a view this frame: those given the frame's input and stepped.
    open: Vec<bool>,
    typed: Vec<char>,
    records: Vec<RawKey>,
    focus_events: Vec<bool>,
    ime_messages: Vec<(Message, ResultString)>,
    /// Whether the current `GameMode::Loading` session started as an area transition, in which case the 7 HUD Ruffle
    /// players are hidden rather than closed and rebuilt (DAOLib `src/perf/fastload/Hud.cpp`).
    hud_kept_across_transition: bool,
    /// Whether the host window is currently unfocused (`WindowFocused(false)`), kept across minimized frames and
    /// applied to newly created movies so focus state never desynchronizes across Alt-Tab.
    window_unfocused: bool,
    /// Per-movie flags carried across `GUISystem::Update` (0x00523B80) step -> callback -> token/draw phases.
    just_started: Vec<bool>,
    view_updated: Vec<bool>,
    outro_done: Vec<bool>,
    touched: Vec<bool>,
    stepped_frame: Vec<bool>,
    invokes: Vec<Invoke>,
    portraits: PortraitTargets,
    front_end_nav: FrontEndGamepadNav,
    /// Active `OptionsMenu.ms_nCurrentTab` captured across PC <-> Console `optionsmenu` hot-swaps so switching input
    /// modes keeps the player on the same tab (`Game` / `Controls` / `Audio` / `Video` / `Paragon`).
    pending_options_tab: Option<i32>,
    /// Currently displayed Detailed Stats formula hover URL (`paragon-formula:...`) on a parchment menu, so moving
    /// off the number clears only our tooltip without disturbing native movie tooltips.
    formula_tooltip: Option<String>,
}

/// Host-driven gamepad focus state for vanilla PC front-end movies (`startmenu2`, `newgame`, `credits`) that ship
/// without `_global.Gamepad` listeners.
#[derive(Default)]
struct FrontEndGamepadNav {
    movie: String,
    focused_clip: String,
    /// Last highlighted button on `startmenu2`'s main menu (from controller or mouse hover) so returning from a
    /// sub-menu or switching from mouse hover to controller continues from that item instead of jumping to top.
    remembered_start_menu_clip: String,
    /// Highlighted item clip inside `startmenu2`'s `ModuleList` scene (Other Campaigns / Credits picker).
    module_list_clip: String,
    /// Last hovered/selected item inside `startmenu2`'s `ModuleList` scene for seamless mouse -> controller handoff.
    remembered_module_list_clip: String,
    /// Last hovered/focused button inside `newgame` (`GameButton0_mc` / `GameButton1_mc`).
    remembered_new_game_clip: String,
}

fn movie_info_for(name: &str, has_gui: bool, finished: bool) -> MovieInfo {
    MovieInfo {
        flags: pointer::scene_flags(name),
        state: if finished {
            pointer::STATE_FINISHED
        } else if has_gui {
            pointer::STATE_SHOWN
        } else {
            0
        },
    }
}

/// Pointer routing metadata (`MovieInfo`) for a movie.
///
/// `GuiMovie::SetActive(false)` (0x00518CB0) hides a movie without altering `state` (`IsShown` 0x005184D0), so a
/// loaded hidden movie keeps `STATE_SHOWN` and `SendMouseMoves` (0x00515680) can still clear `Pointer::capture`
/// when all mouse buttons are up.
fn movie_info(movie: &crate::ui::gui::movies::Movie) -> MovieInfo {
    movie_info_for(&movie.name, movie.gui.is_some(), movie.finished)
}

/// Propagates window focus transitions (`GFxMovieRoot::HandleEvent` 0x009503F0 SetFocus/KillFocus) to a loaded movie,
/// regardless of whether its scene is currently open or hidden.
fn apply_focus(gui: &mut Gui, focus_events: &[bool], window_unfocused: bool, remote_focus: bool, created: bool) {
    if created && window_unfocused && !remote_focus {
        gui.set_focus(false);
    }
    for &focused in focus_events {
        gui.set_focus(focused);
    }
    if remote_focus && !gui.focused() {
        gui.set_focus(true);
    }
}

/// The portraits' live targets: one texture a renderer, by its name (`PortraitRenderer::Setup` 0x007F3E20 makes the
/// target and hands its name over as the creature's `Portrait` token), which the movies' `img://<name>` show.
#[derive(Default)]
pub(super) struct PortraitTargets {
    drawn: MessageCursor<crate::ui::portrait::PortraitDrawn>,
    next_generation: u64,
    next_draw_rev: u64,
    textures: std::collections::HashMap<String, (u64, u64, paragon_gui::player::wgpu::Texture)>,
}

/// Synchronizes a loaded movie's Ruffle `img://` portrait URL bindings with [`PortraitTargets`]:
/// always unbinds portrait names that left `targets.textures` or were recreated with a new generation
/// (even on hidden movies so resized textures drop immediately), binds active portraits when `bind_active` is set,
/// and notifies Ruffle via [`Gui::mark_bitmaps_changed`] whenever a bound portrait texture receives a fresh draw.
fn sync_movie_portraits(movie: &mut crate::ui::gui::movies::Movie, targets: &PortraitTargets, bind_active: bool) {
    // Also unbind stale portrait textures from any dormant alternate-mode player so resized/removed targets drop immediately.
    if let Some(dormant) = movie.dormant.as_mut() {
        dormant.portraits_bound.retain(|name, (bound_gen, _)| {
            if targets.textures.get(name).map(|(generation, _, _)| *generation) == Some(*bound_gen) {
                true
            } else {
                dormant.gui.unbind_url_bitmap(&format!("img://{name}"));
                false
            }
        });
    }
    let Some(gui) = movie.gui.as_mut() else {
        movie.portraits_bound.clear();
        return;
    };
    movie.portraits_bound.retain(|name, (bound_gen, _)| {
        if targets.textures.get(name).map(|(generation, _, _)| *generation) == Some(*bound_gen) {
            true
        } else {
            gui.unbind_url_bitmap(&format!("img://{name}"));
            false
        }
    });
    if bind_active {
        let mut updated = false;
        for (name, (generation, draw_rev, texture)) in &targets.textures {
            if let Some((_, bound_rev)) = movie.portraits_bound.get_mut(name) {
                if *bound_rev != *draw_rev {
                    *bound_rev = *draw_rev;
                    updated = true;
                }
            } else if gui.bind_url_bitmap(&format!("img://{name}"), texture.clone()) {
                movie.portraits_bound.insert(name.clone(), (*generation, *draw_rev));
            }
        }
        if updated {
            gui.mark_bitmaps_changed();
        }
    }
}

/// The portraits' targets drawn as `PortraitRenderer::Render` (0x007F46E0) draws them: each picture the studio made,
/// drawn into its renderer's target (made on the movies' device at the picture's size the first time), so a movie that
/// shows it shows the new picture with no reload; the targets of names no creature holds any more (`ReleasePortrait`
/// 0x0069F470) let go.
fn portrait_targets(world: &World, shared: &Shared, targets: &mut PortraitTargets) {
    let (Some(drawn), Some(names), Some(registered)) = (
        world.get_resource::<BevyMessages<crate::ui::portrait::PortraitDrawn>>(),
        world.get_resource::<crate::ui::portrait::PortraitNames>(),
        world.get_resource::<crate::ui::portrait::Registered>(),
    ) else {
        return;
    };
    let device = shared.0.device.lock().unwrap();
    let Some(device) = device.as_ref() else { return };
    let registered = registered.0.lock().unwrap();
    for drawn in targets.drawn.read(drawn) {
        let Some(picture) = registered.get(&drawn.name.to_ascii_lowercase()) else {
            continue;
        };
        let size = paragon_gui::player::wgpu::Extent3d {
            width: picture.width,
            height: picture.height,
            depth_or_array_layers: 1,
        };
        let needs_create = targets
            .textures
            .get(&drawn.name)
            .is_none_or(|(_, _, texture)| texture.size() != size);
        if needs_create {
            targets.next_generation = targets.next_generation.wrapping_add(1);
            let generation = targets.next_generation;
            let texture = device
                .device
                .create_texture(&paragon_gui::player::wgpu::TextureDescriptor {
                    label: Some("paragon portrait"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: paragon_gui::player::wgpu::TextureDimension::D2,
                    format: paragon_gui::player::wgpu::TextureFormat::Rgba8Unorm,
                    usage: paragon_gui::player::wgpu::TextureUsages::TEXTURE_BINDING
                        | paragon_gui::player::wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                });
            targets.textures.insert(drawn.name.clone(), (generation, 0, texture));
        }
        let Some((_, draw_rev, texture)) = targets.textures.get_mut(&drawn.name) else {
            continue;
        };
        device.queue.write_texture(
            texture.as_image_copy(),
            &picture.rgba,
            paragon_gui::player::wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(picture.width * 4),
                rows_per_image: None,
            },
            size,
        );
        targets.next_draw_rev = targets.next_draw_rev.wrapping_add(1);
        *draw_rev = targets.next_draw_rev;
    }
    targets
        .textures
        .retain(|name, _| names.0.values().any(|held| held == name));
}

/// InvokeCallbackMessage (0x0060EDF8) enters the movie while the input is being dispatched.
/// Both the swap button and ability slots act on the character selected at the keypress.
pub(in crate::ui) fn quickbar_key(
    In(key): In<crate::input::KeyMessage>,
    world: &mut World,
    mut spare: Local<Option<paragon_core::world::World>>,
) {
    let Some(lend) = world.get_non_send::<Lend>().cloned() else {
        return;
    };
    if !Lending::can_lend(world) || world.get_non_send::<Movies>().is_none() {
        return;
    }
    if world.resource::<SharedTree>().lock().front_end != 2 {
        return;
    }
    let console_active = world.resource::<SharedTree>().lock().controller.console_ui_active();
    let mut movies = std::mem::take(&mut *world.non_send_mut::<Movies>());
    if console_active
        && let crate::input::KeyMessage::ActivateQuickslot(n) = key
        && let Some(gui) = updates::callback_target(&mut movies, "battlemenu")
    {
        super::tree_refresh::selection_changed(world);
        super::tree_refresh::pressed_slot(world, n);
        // `BattleMenu.ActivateQuickslot` takes the 1-based button index `1..=3` (X/Y/B) and uses its own
        // `BattleMenu.m_Page` (`0` = slots 1..3, `1` = slots 4..6) to press the right Battle Menu slot.
        let want_page = if n > 3 { 1.0 } else { 0.0 };
        let button_slot = if n > 3 { ((n - 1) % 3) + 1 } else { n };
        let _lending = Lending::new(&lend, world, &mut spare);
        if gui.get_variable("BattleMenu.m_Page") != ExternalValue::Number(want_page) {
            let page_arg = if n > 3 { 2.0 } else { 1.0 };
            gui.invoke("BattleMenu", "TogglePage", &[ExternalValue::Number(page_arg)]);
        }
        gui.invoke(
            "BattleMenu",
            "ActivateQuickslot",
            &[ExternalValue::Number(f64::from(button_slot))],
        );
    } else if let Some(gui) = updates::callback_target(&mut movies, "quickbar") {
        use crate::input::KeyMessage;
        super::tree_refresh::selection_changed(world);
        let (method, argument) = match key {
            KeyMessage::ActivateQuickslot(n) => {
                super::tree_refresh::pressed_slot(world, n);
                ("ActivateQuickslot", n.to_string())
            }
            KeyMessage::SwitchWeaponSet => ("SwitchWeaponSet", String::new()),
            _ => unreachable!(),
        };
        let _lending = Lending::new(&lend, world, &mut spare);
        gui.invoke("Quickbar", method, &[ExternalValue::String(argument)]);
    }
    *world.non_send_mut::<Movies>() = movies;
}

/// Movie hooks answer ActionScript synchronously and can run arbitrary NSS scripts. The drive lends them the
/// app's world during playback, then publishes the frame's input and image changes after the world is returned.
pub(super) fn drive(
    world: &mut World,
    windows: &mut QueryState<&mut Window, With<PrimaryWindow>>,
    mut raw: Local<Raw>,
    mut keep: Local<Kept>,
) {
    if !Lending::can_lend(world)
        || !world.contains_resource::<Assets<Image>>()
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
        || !world.contains_resource::<BevyMessages<crate::input::KeyMessage>>()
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

/// The movie `i` if it takes input this frame: open, its player ready.
fn takes_input<'a>(movies: &'a mut Movies, open: &[bool], i: usize) -> Option<&'a mut crate::ui::gui::movies::Movie> {
    let movie = movies.list.get_mut(i).filter(|_| open.get(i) == Some(&true))?;
    movie.gui.as_ref().is_some_and(Gui::is_ready).then_some(movie)
}

/// Resolves the `Call::Sync` target and button state for `SendMouseMoves` (0x00515680).
/// Open movies take full sync; a hidden movie that is still `IsShown()` and holding a button
/// receives `[false; 3]` once any held button is released so `pointer::sync_buttons` releases and
/// clears the held mask without re-pressing another still-down button on the hidden movie.
fn sync_call_target<'a>(
    movies: &'a mut Movies,
    open: &[bool],
    i: usize,
    down: [bool; 3],
) -> Option<(&'a mut crate::ui::gui::movies::Movie, [bool; 3])> {
    let movie = movies.list.get_mut(i)?;
    if !movie.gui.as_ref().is_some_and(Gui::is_ready) {
        return None;
    }
    if open.get(i) == Some(&true) {
        return Some((movie, down));
    }
    if !movie.hid || movie.finished {
        return None;
    }
    // `down` is in manager order `[left(0), middle(2), right(1)]`; `held`/`double` are indexed by
    // engine button ID `[left(0), right(1), middle(2)]`.
    let any_released = [(0, 0), (1, 2), (2, 1)]
        .into_iter()
        .any(|(slot, idx)| !down[slot] && (movie.held[idx] || movie.double[idx]));
    any_released.then_some((movie, [false; 3]))
}

/// Returns the active editable text field's viewport position `(x, y)` across open ready movies,
/// preferring the front pointer movie so hovered tooltips do not disrupt an active composition.
fn active_ime_target(movies: &Movies, open: &[bool], front: Option<usize>) -> Option<(f64, f64)> {
    let target_of = |i: usize| -> Option<(f64, f64)> {
        if open.get(i) != Some(&true) {
            return None;
        }
        let movie = movies.list.get(i)?;
        if movie.hid {
            return None;
        }
        movie.gui.as_ref().filter(|g| g.is_ready())?.ime_target()
    };
    if let Some(front) = front
        && let Some(pos) = target_of(front)
    {
        return Some(pos);
    }
    (0..movies.list.len()).rev().find_map(target_of)
}

/// Converts a movie viewport pixel position into logical client-area window coordinates for
/// `Window::ime_position` (`bevy_winit` forwards it as `LogicalPosition`), accounting for pillarbox
/// offset, offscreen render scaling, and window DPI scale factor.
fn ime_logical_position(viewport_pos: (f64, f64), view_x: u32, render_size: (u32, u32), window: &Window) -> Vec2 {
    if render_size.0 == 0 || render_size.1 == 0 {
        return Vec2::ZERO;
    }
    let rx = (viewport_pos.0 + f64::from(view_x)) as f32;
    let ry = viewport_pos.1 as f32;
    let width = window.width();
    let height = window.height();
    Vec2::new(
        (rx * width / render_size.0 as f32).clamp(0.0, width),
        (ry * height / render_size.1 as f32).clamp(0.0, height),
    )
}

/// Updates `Window::ime_enabled` and `Window::ime_position` only on transitions or caret movement,
/// avoiding per-frame Bevy `Changed<Window>` triggers and redundant winit IME calls.
fn sync_window_ime(mut window: Mut<'_, Window>, target: Option<Vec2>) {
    match target {
        Some(pos) => {
            if !window.ime_enabled {
                window.ime_enabled = true;
            }
            if (window.ime_position - pos).length_squared() > 0.25 {
                window.ime_position = pos;
            }
        }
        None => {
            if window.ime_enabled {
                window.ime_enabled = false;
            }
        }
    }
}

fn drive_movies(
    world: &mut World,
    windows: &mut QueryState<&mut Window, With<PrimaryWindow>>,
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
    let mut taken = world.resource_mut::<GuiTaken>();
    if taken.0 {
        taken.0 = false;
    }
    let render_res = world
        .get_resource::<crate::render::render_scale::RenderResolution>()
        .copied();
    let window_query = windows.query(world);
    let Ok(window) = window_query.single() else {
        return;
    };
    let size = render_res.map_or_else(
        || (window.physical_width(), window.physical_height()),
        |res| res.effective_size(window),
    );
    if size.0 == 0 || size.1 == 0 {
        // Still drain window focus transitions while minimized so hidden and loaded movies never miss Alt-Tab
        // KillFocus/SetFocus notifications before returning.
        if let Some(focus) = world.get_resource::<BevyMessages<bevy::window::WindowFocused>>() {
            keep.focus_events.clear();
            keep.focus_events.extend(raw.focus.read(focus).map(|f| f.focused));
            if let Some(&last) = keep.focus_events.last() {
                keep.window_unfocused = !last;
            }
            // While minimised no movie is made and the remote control has no say: the window's events alone.
            for gui in movies.list.iter_mut().filter_map(|movie| movie.gui.as_mut()) {
                apply_focus(gui, &keep.focus_events, keep.window_unfocused, false, false);
            }
        }
        // A minimised window drives no movie: the floaty layer waits with it (floaty.rs stops at `floaty_ready`)
        // rather than gathering every frame's lists for the movie to take all at once when the window comes back (#617).
        world.resource::<SharedTree>().lock().floaty_ready = false;
        if let Ok(window) = windows.single_mut(world) {
            sync_window_ime(window, None);
        }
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
    let font_scale = world
        .get_resource::<paragon_plugin::gui::UiFontScale>()
        .copied()
        .unwrap_or_default()
        .clamped();
    let delta = world.resource::<Time<Real>>().delta_secs();
    // After a long frame the interface's animation runs slower than real time rather than jumping.
    let dt = delta.min(GUI_FRAME_STEP_LIMIT);
    let (gamepad_mode, mode_switched_this_frame) = world
        .get_resource::<crate::input::controller::ControllerState>()
        .map_or((false, false), |c| (c.is_gamepad(), c.mode_switched_this_frame));
    // The pointer: the window's, or what the remote control set (a test with no window to point at), in the interface's
    // rectangle (`MouseToViewport` 0x00510850); outside it, or with the pointer out of the window, there is none.
    // In Gamepad mode the OS cursor is hidden, so ignore the stationary window cursor (keeping explicit test cursors)
    // to prevent stray Flash rollover highlights (e.g. double highlight bars on the Start Menu).
    let raw_pointer = world
        .resource::<GuiInput>()
        .cursor
        .or_else(|| {
            (!gamepad_mode)
                .then(|| {
                    window
                        .physical_cursor_position()
                        .map(|c| (f64::from(c.x), f64::from(c.y)))
                })
                .flatten()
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
        pointer_buttons,
        physical_buttons,
        remote_focus,
        layout,
        mut taken,
    } = input::read(world, raw, keep);
    if let Some(&last) = keep.focus_events.last() {
        keep.window_unfocused = !last;
    }
    let window_unfocused = keep.window_unfocused;
    let Kept {
        typed,
        records,
        focus_events,
        ime_messages,
        ..
    } = keep;
    let pointer_buttons = if mode_switched_this_frame {
        typed.clear();
        [false; 3]
    } else {
        pointer_buttons
    };
    let tree = world.resource::<SharedTree>().clone();
    let shared = world.resource::<Shared>().clone();
    portrait_targets(world, &shared, &mut keep.portraits);
    let lend = world.non_send::<Lend>().clone();
    let sounds = world.resource::<crate::audio::gamesound::InterfaceSounds>().clone();
    let scaleform = world.get_resource::<paragon_plugin::gui::ModScaleform>().cloned();
    let gamepad_bridge = world
        .get_resource::<crate::input::controller::GamepadGuiBridge>()
        .cloned();
    let install_index = world.resource::<Install>().0.clone();
    let gamepad_events = world
        .get_resource::<crate::input::controller::ControllerState>()
        .map_or_else(Vec::new, |c| c.movie_events.clone());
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
    // Snapshot before movie callbacks can change it, retaining the string's capacity across frames.
    let illegal = &mut keep.illegal;
    illegal.clone_from(&tree.lock().illegal);
    // Shift retained pointer indices if `sync_mod_movies` inserted any late-registered mod movies.
    for insert_at in movies.inserted_places.drain(..) {
        let mut drag = std::mem::take(&mut keep.pointer.drag);
        let mut capture = keep.pointer.capture.take();
        let stale_hits: Vec<usize> = keep
            .pointer
            .hits()
            .iter()
            .copied()
            .filter(|&m| m >= insert_at)
            .collect();
        for m in stale_hits {
            keep.pointer.forget(m);
        }
        for m in &mut drag {
            if *m >= insert_at {
                *m += 1;
            }
        }
        if let Some(c) = capture.as_mut()
            && *c >= insert_at
        {
            *c += 1;
        }
        keep.pointer.drag = drag;
        keep.pointer.capture = capture;
    }
    // `ScaleformManager::Update` 0x00516760: the keys go to the movie in front under the pointer as it stood at the
    // last update, then the moves (`SendMouseMoves` 0x00515680), then the movies are stepped.
    let keys_to = keep.pointer.front();
    let infos = &mut keep.infos;
    infos.clear();
    infos.extend(movies.list.iter().map(movie_info));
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
        // The view's HitTest (CALL at 0x00515621): Ruffle's native `hit_test_stage` is the visible-shapes kind.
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
    // `Input::IsDown` of the three mouse inputs, in the manager's order (0x36 left, 0x37 middle, 0x38 right).
    let [left, right, middle] = pointer_buttons;
    let buttons = [left, middle, right];
    // The full-screen scenes closed since the last frame (`CloseScene` 0x00606650 → `GUISystem::CloseScreen`
    // 0x00523FF0): each movie is told below; a scene whose movie is not played has nothing to tell.
    let closed = tree.lock().full_screens.take_closed();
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
        // The scenes shown, hidden and closed and the views made (`CreateMovieView` 0x00514940): the movies that take
        // the frame's input and are stepped.
        let movie_count = movies.list.len();
        keep.open.clear();
        keep.open.resize(movie_count, false);
        keep.touched.clear();
        keep.touched.resize(movie_count, false);
        keep.stepped_frame.clear();
        keep.stepped_frame.resize(movie_count, false);
        let (use_console_ui, container_open, desired_platform, top_screen, popup_open, examine_open) = {
            let t = tree.lock();
            (
                t.controller.console_ui_active(),
                t.container.is_some(),
                t.controller.platform_name(),
                t.top(),
                t.popup,
                t.controller.examine.open
                    || !t.controller.examine.text.is_empty()
                    || t.written
                        .get("GUIPopupLayer.ExamineText")
                        .is_some_and(|s| !s.is_empty()),
            )
        };
        let overlay_generation = install_index.overlay_generation();
        for (i, movie) in movies.list.iter_mut().enumerate() {
            // Hot-swap between PC and console `.gfx` (or `gp_inventory` <-> `gp_container`), and reload in-game
            // HUD/UI movies when `Scaleform.Platform` changes (`"PC"` <-> `"XBOX"` <-> `"PS3"`) so BioWare's
            // built-in `SceneManager.SetSafeZone` (`1.0` on PC vs `0.9` on console) and button glyphs update cleanly.
            // Persistent HUD/overlay movies (`minimap`, `portraits`, `notifications`, `floatylayer`, `popuplayer`)
            // keep their alternate-mode player warm in `movie.dormant` so PC <-> controller switches happen without
            // tearing down and rebuilding 5 Ruffle players on every toggle.
            // Skip full-screen movies currently buried underneath another pushed screen or modal popup (e.g.
            // `MainMenu` hidden behind `Options`/`SaveLoad`, or `Options` behind a confirmation box), so reloading
            // cannot recreate hidden contents on top of the active screen; they reload cleanly once on top again.
            if movie.mod_movie.is_none() && movie.gui.is_some() && !movie.loaded_stem.is_empty() {
                let logical_stem = movie
                    .name
                    .strip_suffix(".gfx")
                    .or_else(|| movie.name.strip_suffix(".swf"))
                    .unwrap_or(&movie.name);
                let movie_screen = paragon_core::gui::full_screen::Screen::of_movie(logical_stem);
                let buried_under_pushed = movie_screen != paragon_core::gui::full_screen::Screen::None
                    && (popup_open
                        || (top_screen != paragon_core::gui::full_screen::Screen::None
                            && top_screen.movie() != logical_stem));
                let popup_busy = logical_stem == "popuplayer" && (popup_open || examine_open);
                let desired_stem = paragon_core::gui::controller::resolve_movie_stem(
                    logical_stem,
                    use_console_ui,
                    container_open,
                    |candidate| {
                        install_index.has(&format!("{candidate}.swf")) || install_index.has(&format!("{candidate}.gfx"))
                    },
                )
                .to_owned();
                let platform_sensitive = paragon_core::gui::controller::movie_uses_console_platform(logical_stem);
                let effective_font_scale = if super::movies::is_console_movie_stem(&desired_stem) {
                    paragon_plugin::gui::UiFontScale::DEFAULT
                } else {
                    font_scale
                };
                let font_changed = movie.loaded_font_scale != effective_font_scale
                    && (logical_stem != "optionsmenu"
                        || top_screen != paragon_core::gui::full_screen::Screen::Options
                        || !movie.held[0]);
                if !buried_under_pushed
                    && !popup_busy
                    && (movie.loaded_stem != desired_stem
                        || (platform_sensitive && movie.loaded_platform != desired_platform)
                        || font_changed)
                {
                    if !font_changed && retains_dormant_variant(&movie.name) {
                        let had_listener = gamepad_bridge.as_ref().is_some_and(|gb| gb.has_listener(&movie.name));
                        let woken = movie.swap_dormant_variant(
                            &desired_stem,
                            desired_platform,
                            platform_sensitive,
                            overlay_generation,
                            effective_font_scale,
                            had_listener,
                            &shared,
                            i,
                        );
                        keep.pointer.forget(i);
                        if let Some(gb) = &gamepad_bridge {
                            gb.forget_movie(&movie.name);
                            if woken == Some(true) {
                                gb.enable_events(&movie.name);
                            }
                        }
                        if woken.is_some() {
                            keep.touched[i] = true;
                            if let Some(gui) = movie.gui.as_mut() {
                                let want_focused = !window_unfocused || remote_focus;
                                if gui.focused() != want_focused {
                                    gui.set_focus(want_focused);
                                }
                                if movie.name == "floatylayer" {
                                    sync_floaty_stage(gui, &tree);
                                }
                            }
                            if movie.name == "minimap" {
                                keep.map_batch.0 = 0;
                            }
                        } else if movie.name == "floatylayer" {
                            let mode = if use_console_ui {
                                paragon_core::gui::controller::UiMode::Console
                            } else {
                                paragon_core::gui::controller::UiMode::Pc
                            };
                            tree.lock().floaty_variant_reset(mode);
                        }
                    } else {
                        if logical_stem == "optionsmenu"
                            && let Some(gui) = movie.gui.as_mut()
                            && let ExternalValue::Number(tab) = gui.get_variable("OptionsMenu.ms_nCurrentTab")
                        {
                            let tab = tab as i32;
                            if options_tab_to_console_index(tab).is_some() {
                                keep.pending_options_tab = Some(tab);
                            }
                        }
                        let prior_invokes = tree.lock().invokes.len();
                        movie.close_and_remove(at, &tree, &shared, i);
                        if movie.name == "floatylayer" {
                            let mode = if use_console_ui {
                                paragon_core::gui::controller::UiMode::Console
                            } else {
                                paragon_core::gui::controller::UiMode::Pc
                            };
                            tree.lock().floaty_variant_reset(mode);
                        }
                        if movie.name == "minimap" {
                            keep.map_batch.0 = 0;
                        }
                        // Hot-swapping an active pushed screen (e.g. `SaveLoad`/`Options` over `MainMenu`/`StartMenu`)
                        // is not closing the scene: discard `ShowContents` invokes queued by `FinishSceneFromGame` so
                        // buried parent menus do not reappear behind the swapped screen or re-register gamepad input.
                        if movie_screen != paragon_core::gui::full_screen::Screen::None {
                            let mut t = tree.lock();
                            let mut idx = prior_invokes;
                            while idx < t.invokes.len() {
                                if t.invokes[idx].method == "ShowContents" {
                                    t.invokes.remove(idx);
                                } else {
                                    idx += 1;
                                }
                            }
                        }
                        keep.pointer.forget(i);
                        if let Some(gb) = &gamepad_bridge {
                            gb.forget_movie(&movie.name);
                        }
                    }
                }
            }
            let was_hid = movie.hid;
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
                Scene::Open => {
                    if was_hid {
                        keep.touched[i] = true;
                    }
                }
                Scene::Hidden => {
                    // Focus transitions must still reach hidden loaded movies so Alt-Tab out/in while hidden
                    // never leaves a movie permanently unfocused when it reopens.
                    if let Some(gui) = movie.gui.as_mut() {
                        apply_focus(gui, focus_events, window_unfocused, remote_focus, false);
                    }
                    continue;
                }
                Scene::Removed => {
                    // RemoveUnshownMovies (0x00515320) lets the destroyed movie go.
                    keep.pointer.forget(i);
                    if let Some(gb) = &gamepad_bridge {
                        gb.forget_movie(&movie.name);
                    }
                    continue;
                }
            }
            let failed = movie.gui.is_none() && movie.started;
            let asked = create_movie_view(movie.gui.is_some(), failed, ready);
            if asked == MovieView::NoManager {
                break 'step false;
            }
            let created = asked == MovieView::Made;
            if created {
                keep.pointer.forget(i);
                if let Some(gb) = &gamepad_bridge {
                    gb.forget_movie(&movie.name);
                }
                let Some(device) = shared.0.device.lock().unwrap().clone() else {
                    break 'step false;
                };
                let create = movie_view::CreateView {
                    lend: &lend,
                    tree: &tree,
                    shared: &shared,
                    sounds: &sounds,
                    scaleform: scaleform.as_ref(),
                    gamepad: gamepad_bridge.as_ref(),
                    view,
                    scale_factor: ui_scale_factor,
                    smooth_bitmaps,
                    font_scale,
                };
                if !create.make(movie, i, device) {
                    continue;
                }
            }
            let Some(gui) = movie.gui.as_mut() else { continue };
            movie.elapsed += dt;
            // The window's SetFocus and KillFocus (types 8 and 9, `HandleEvent` 0x009503F0), to every movie; and the
            // remote control at the window is the movie's focus, whatever the system's (`GuiInput::attend`): SetFocus
            // where the window's KillFocus took the flag, before the frame's input.
            apply_focus(gui, focus_events, window_unfocused, remote_focus, created);
            keep.open[i] = true;
        }
        // The frame's input in the exe's order: the input's messages, each handled as the input sent it (the external
        // drag's settled with the movie in front, `DispatchMouseDown` 0x00512340 and `DispatchMouseUp` 0x00512480 to
        // the targets the pointer gives in its order, the wheel to the front, 0x005125E0 and 0x005126F0), then
        // `ScaleformManager::Update` 0x00516760: the keys to the movie in front (`SendKeysAndText` 0x00514C90), then
        // the moves (`SendMouseMoves` 0x00515680), all before any movie is stepped.
        let (x, y) = cursor.unwrap_or_default();
        let mut calls = Vec::new();
        {
            // `StartDraggingMessage` 0x0060F3D0 and `StopDraggingMessage` 0x0060F5E0: Tooltips joins the manager's
            // drag list (`StartDragging` 0x005159A0, the capture's buttons brought to the input's first) or leaves it
            // (`StopDragging` 0x005129F0).
            let mut t = tree.lock();
            let beginning = t.drag.beginning;
            if beginning || t.drag.ending {
                let front = keep.pointer.front().and_then(|f| movies.list.get(f));
                t.drag.settle(front.filter(|m| m.gui.is_some()).map(|m| m.name.clone()));
                if let Some(tooltips) = movies.list.iter().position(|m| m.name == "tooltips") {
                    if beginning {
                        calls.extend(keep.pointer.start_dragging(tooltips, buttons));
                    } else {
                        keep.pointer.drag.retain(|&m| m != tooltips);
                    }
                }
            }
        }
        for &event in &keep.cursor {
            let targets = match event {
                input::Cursor::Button { down: true, .. } => keep.pointer.mouse_down_targets(cursor.is_none()),
                input::Cursor::Button { .. } => keep.pointer.mouse_up_targets(cursor.is_none()),
                input::Cursor::Wheel(_) => keep.pointer.front().filter(|_| cursor.is_some()).into_iter().collect(),
            };
            for target in targets {
                let Some(movie) = takes_input(movies, &keep.open, target) else {
                    continue;
                };
                let Some(gui) = movie.gui.as_mut() else { continue };
                keep.touched[target] = true;
                gui.mouse_move(x, y);
                match event {
                    input::Cursor::Wheel(delta) => gui.mouse_wheel(delta),
                    input::Cursor::Button { id, down: false, .. } => {
                        button_up(gui, &mut movie.held, &mut movie.double, id, x, y);
                    }
                    input::Cursor::Button { id, double, .. } => {
                        // Whether the interface or the world takes the click: the topmost thing of the movie that takes
                        // the mouse is under it.
                        let over = gui.over();
                        debug!(
                            "gui {}: press {id} at {x:.0},{y:.0}: {}",
                            movie.name,
                            if over { "taken" } else { "not taken" }
                        );
                        taken.0 |= over;
                        // A press and release in one poll still click the movie but leave no held button.
                        let button = usize::from(id);
                        taken.1[physical_buttons[button]] |= over && pointer_buttons[button];
                        button_down(gui, &mut movie.held, &mut movie.double, id, double, x, y);
                    }
                }
            }
        }
        if let Some(front) = keys_to
            && let Some(movie) = takes_input(movies, &keep.open, front)
            && let Some(gui) = movie.gui.as_mut()
        {
            let mut sent = false;
            for (message, result) in ime_messages.drain(..) {
                gui.ime(message, layout, result);
                sent = true;
            }
            for c in keys::typed_characters(typed, illegal) {
                gui.text_input(c);
                sent = true;
            }
            for event in keys::key_events(records) {
                gui.key(event);
                sent = true;
            }
            if sent {
                keep.touched[front] = true;
            }
        }
        calls.extend(
            keep.pointer
                .send_mouse_moves(at, std::mem::take(&mut keep.under), &keep.infos, buttons),
        );
        for call in calls {
            match call {
                Call::Move { movie, to } => {
                    if let Some(gui) = takes_input(movies, &keep.open, movie).and_then(|m| m.gui.as_mut()) {
                        let before = gui.needs_render();
                        gui.mouse_move(f64::from(to.0), f64::from(to.1));
                        if gui.needs_render() && !before {
                            keep.touched[movie] = true;
                        }
                    }
                }
                Call::Sync { movie, down } => {
                    let index = movie;
                    if let Some((movie, down)) = sync_call_target(movies, &keep.open, index, down)
                        && let Some(gui) = movie.gui.as_mut()
                    {
                        let before = (movie.held, movie.double);
                        sync_buttons(gui, &mut movie.held, &mut movie.double, down, (x, y));
                        if (movie.held, movie.double) != before {
                            keep.touched[index] = true;
                        }
                    }
                }
            }
        }
        // Detailed Stats formula hover tooltips: when hovering an `<a href='paragon-formula:...'>` number on an
        // interactive parchment menu (`abilities`, `levelup`, `chargen`, `skills`), display its formula in DAO's
        // native `tooltips.gfx` FloatingTooltip anchored next to the cursor (never writing `GUI.TooltipText`, which
        // drives the fixed bottom-right corner tooltip).
        let hovered_formula = movies.list.iter_mut().enumerate().rev().find_map(|(idx, movie)| {
            if !keep.open[idx] || !super::movies::is_parchment_ability_movie(&movie.name) {
                return None;
            }
            let url = movie.gui.as_mut()?.hovered_link_url(at.0, at.1)?;
            url.starts_with(paragon_core::gui::detailed_stats::FORMULA_URL_PREFIX)
                .then_some(url)
        });
        if hovered_formula != keep.formula_tooltip {
            let stage_pos = movies
                .list
                .iter_mut()
                .enumerate()
                .find(|(idx, m)| keep.open[*idx] && m.name == "tooltips")
                .and_then(|(_, m)| m.gui.as_mut())
                .map_or((f64::from(at.0), f64::from(at.1)), |g| {
                    g.viewport_to_stage(f64::from(at.0), f64::from(at.1))
                });
            let mut t = tree.lock();
            if let Some(ref url) = hovered_formula
                && let Some(html) = paragon_core::gui::detailed_stats::format_formula_tooltip_html(url)
            {
                t.set_attribute("GUITooltips.HostX", &format!("{}", stage_pos.0.round() as i32));
                t.set_attribute("GUITooltips.HostY", &format!("{}", stage_pos.1.round() as i32));
                t.set_attribute("GUITooltips.HostWidth", "16");
                t.set_attribute("GUITooltips.HostHeight", "16");
                t.set_attribute("GUITooltips.HostAnchor", "9"); // ANCHOR_BOTTOMRIGHT
                t.set_attribute("GUITooltips.TooltipAnchor", "6"); // ANCHOR_TOPLEFT
                t.set_attribute("GUITooltips.TooltipType", "2"); // TOOLTIP_TYPE_MULTILINE_FLOATING
                t.set_attribute("GUITooltips.MinTooltipWidth", "140");
                t.set_attribute("GUITooltips.MaxTooltipWidth", "230");
                t.set_attribute("GUITooltips.TooltipText", &html);
            } else if keep.formula_tooltip.is_some() {
                t.set_attribute("GUITooltips.TooltipText", "");
            }
            keep.formula_tooltip = hovered_formula;
        }

        // `GUISystem::Update` (0x00523B80) runs in three global phases across all movies:
        // 1) `ScaleformManager::Update` (0x00516760): step & start every open movie;
        // 2) `MessageRegistry::DeliverPosted` (0x004D8380): deliver posted invokes & stops across all loaded movies;
        // 3) `ScaleformManager::DeliverAllTokens`: pump token observers, push host updates, and render visible movies.
        keep.just_started.clear();
        keep.just_started.resize(movie_count, false);
        keep.view_updated.clear();
        keep.view_updated.resize(movie_count, false);
        keep.outro_done.clear();
        keep.outro_done.resize(movie_count, false);

        // Reconcile Flash's `RadialQuickbar.s_bVisible` against `tree.controller.radial_open` BEFORE Phase 1 steps
        // any timeline (and again right after Phase 1 if `radialquickbar` just finished starting on its first open).
        // Running `SafeShowRadialQuickbar()` before `step()` clears any stale `s_PrimaryController.OnFinished`
        // closing tween before it can fire `HideGUIScreen RadialQuickbar`, and level-triggered sync guarantees
        // `SafeHideRadialQuickbar()` always runs whenever the host closes the wheel (including Hold-LT AoE casts).
        let (want_radial_open, radial_toggle) = {
            let t = tree.lock();
            (
                t.controller.radial_open,
                t.options.number("GameOptions.RadialToggle") != 0.0,
            )
        };
        sync_radial_quickbar(movies, &keep.open, &mut keep.touched, want_radial_open, radial_toggle);

        // Phase 1: sync portrait targets across loaded movies, then step, initialize, lay out, and advance outro state.
        for (i, movie) in movies.list.iter_mut().enumerate() {
            // Unbind removed/resized portrait textures on every loaded movie (including hidden HUD movies),
            // and bind active portrait targets into open movies before their step loads `img://<name>`.
            sync_movie_portraits(movie, &keep.portraits, keep.open[i]);
            let Some(gui) = movie.gui.as_mut().filter(|_| keep.open[i]) else {
                continue;
            };
            // `MovieRecord::Step` 0x0051ADA0 and `DeliverTokens` 0x00519B00: while the loading task runs only the
            // loading movies are stepped and given their tokens.
            let runs = pointer::runs_in_load(loading_task, pointer::scene_flags(&movie.name));
            if runs && !movie.started && !gui.is_ready() {
                gui.preload_imports();
            } else if runs {
                let _span = bevy::log::info_span!("gui tick").entered();
                let scale = *movie.time_scale.lock().unwrap();
                let before = gui.needs_render();
                step(gui, &movie.name, movie.outro_played, scale, dt);
                let ran_flash_frame = gui.needs_render() && !before;
                keep.stepped_frame[i] = ran_flash_frame;
                if before {
                    keep.touched[i] = true;
                }
                // StartSceneFromGame below registers and collects the first batch. Poll batches on Flash's 30 Hz
                // cadence or immediately when input, callbacks, or loading-cover updates touched the movie.
                if movie.started
                    && (ran_flash_frame
                        || keep.touched[i]
                        || is_loading_cover_movie(&movie.name)
                        || movie.token_accum + delta >= TOKEN_PUMP_INTERVAL_SECS)
                {
                    gui.process_observer_batches();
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
            keep.view_updated[i] = view_updated;
            if view_updated {
                gui.resize_with_scale(view, ui_scale_factor);
                movie.size = view;
                movie.scale = ui_scale_factor;
                movie.last_hit = None;
                if movie.started {
                    update_movie_layouts(&movie.name, gui, &tree);
                }
            }
            let just_started = !movie.started;
            keep.just_started[i] = just_started;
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
                if movie.loaded_stem.starts_with("gp_")
                    || paragon_core::gui::controller::is_console_hud_movie(&movie.loaded_stem)
                {
                    // Bypass any Ferelden-On-The-Couch `ExternalCommands.GPOwns` detour so console movies talk
                    // straight to Paragon's native `GetValue` / `TokenManager` pipeline; a no-op on untouched movies.
                    gui.set_variable("ExternalCommands.GPOwns", ExternalValue::Undefined);
                }
                if movie.loaded_stem.eq_ignore_ascii_case("gp_abilities") {
                    // Use BioWare's synchronous `LoadAbilityContainers` instead of the Xbox 360 incremental loader
                    // (`Abilities.INCREMENTAL = 1`), which creates only 1 talent/spell row every 4 frames (~1+ s pop-in).
                    gui.set_variable("Abilities.INCREMENTAL", ExternalValue::Number(0.0));
                }
                gui.start_scene_from_game();
                if movie.loaded_stem.eq_ignore_ascii_case("gp_chargen")
                    && gui.get_variable("CharGen.bShowPreChargenChoices") == ExternalValue::Bool(true)
                    && matches!(
                        gui.get_variable("SceneManager.sm_sCurrentSceneName"),
                        ExternalValue::String(ref scene) if scene == "RaceGender"
                    )
                {
                    // Restore vanilla's Create/Import choice scene (`CharacterGeneration`) when a patched
                    // `gp_chargen.gfx` skips straight to `RaceGender`; a no-op on untouched vanilla movies.
                    gui.invoke(
                        "SceneManager",
                        "PlayScene",
                        &[ExternalValue::String("CharacterGeneration".into())],
                    );
                }
                // `OpenMovie` (0x00514B10) -> `StartSceneFromGame` (0x00518D2D) does not call
                // `MovieUtils.UpdateAllLayouts()` (`0x00511D20` runs only on resize/viewport changes):
                // `SceneManager.BeginScene` sets `SafeZone(1.0)` for `"PC"` movies and lays out each
                // `GUIElement` once in parent-before-child order before child `_init` callbacks can hide
                // children (e.g. `conversation.gfx` `InitBackground` hiding `ResponseBackground_mc` when
                // `m_nLetterboxHeight >= 40`, which zeroes `ButtonContainer_mc._height` under
                // `GFxSprite::GetBounds` and would push the response list 175 px off-screen if
                // `UpdateAllLayouts` re-ran before responses appeared). Console-platform movies
                // (`Scaleform.Platform != "PC"`) still need `update_movie_layouts` to replace
                // `BeginScene`'s hardcoded `0.9` safe zone with Paragon's `CONSOLE_SAFE_ZONE` (0.85) or `1.0`.
                let needs_post_start_layout = tree.lock().controller.console_ui_active()
                    && paragon_core::gui::controller::movie_uses_console_platform(&movie.name);
                if needs_post_start_layout {
                    update_movie_layouts(&movie.name, gui, &tree);
                } else if movie.name == "floatylayer" {
                    sync_floaty_stage(gui, &tree);
                }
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
                keep.touched[i] = true;
            }
            if advance_outro(gui, &movie.name, &mut movie.outro_played, &tree, loading_task) {
                // `GuiMovie::Step` (0x0051ADA0) calls `GUISystem::CloseScreen` synchronously when
                // `_root.WaitingToBeStopped` is consumed so the outro movie stops and drops on this frame instead
                // of remaining live to wrap or rewind to Frame 1 (an opaque solid-black cover on `load_town.gfx`).
                movie.close_and_remove(at, &tree, &shared, i);
                keep.pointer.forget(i);
                keep.open[i] = false;
                keep.outro_done[i] = true;
                continue;
            }
            // Enforce host-owned visibility overrides live (read-only when already hidden; self-heals if Flash
            // places or recreates the clip on a later frame). Only applies to PC movie instance names.
            if movie.loaded_stem == movie.name
                && let Some((_, path)) = PAPERDOLL_ART.iter().find(|(m, _)| *m == movie.name)
            {
                gui.enforce_variable(path, ExternalValue::Bool(false));
            }
            if movie.loaded_stem.eq_ignore_ascii_case("gp_chargen") {
                restore_chargen_backdrop(gui, movie.own);
            }
        }

        // Phase 2: deliver sounds, posted invokes, and posted stops across all loaded movies before token delivery.
        // Reconcile `radialquickbar` again in case Phase 1 just started it for the first time.
        sync_radial_quickbar(movies, &keep.open, &mut keep.touched, want_radial_open, radial_toggle);
        sync_pending_options_tab(movies, &keep.open, &mut keep.touched, &mut keep.pending_options_tab);
        for row in tree.lock().gui_sounds.drain(..) {
            sounds.push(row, "Click");
        }
        updates::deliver_callbacks(
            &tree,
            movies,
            &mut keep.invokes,
            &mut keep.pointer,
            at,
            &mut keep.touched,
        );
        let radial_page = tree.lock().controller.radial_page;
        deliver_gamepad_input(
            movies,
            &keep.open,
            &mut keep.touched,
            &mut keep.front_end_nav,
            gamepad_bridge.as_ref(),
            gamepad_mode,
            &gamepad_events,
            radial_page,
        );
        // If Flash hid the radial wheel synchronously during gamepad input (e.g. B or skill activation in Toggle-LT
        // mode), mirror that to `tree.controller.radial_open` immediately instead of waiting ~10 tween frames for
        // `OnFinished -> HideGUIScreen RadialQuickbar`.
        if want_radial_open && radial_quickbar_visible(movies, &keep.open) == Some(false) {
            tree.lock().controller.radial_open = false;
        }

        // Phase 3: deliver token updates (`DeliverAllTokens`), host batches, external drag, and draw visible movies.
        tree.lock().resolution = size;
        for (i, movie) in movies.list.iter_mut().enumerate() {
            let Some(gui) = movie.gui.as_mut().filter(|g| keep.open[i] && g.is_ready()) else {
                continue;
            };
            let runs = pointer::runs_in_load(loading_task, pointer::scene_flags(&movie.name));
            // (The tree is locked once per observer scan and released before callbacks ask the hook for more.)
            let mut paperdoll_refresh = keep.stepped_frame[i];
            if runs {
                let immediate = keep.just_started[i]
                    || keep.view_updated[i]
                    || keep.touched[i]
                    || keep.stepped_frame[i]
                    || is_loading_cover_movie(&movie.name);
                if let Some(pump_dt) = take_token_pump_dt(&mut movie.token_accum, delta, immediate) {
                    let _span = bevy::log::info_span!("gui pump_tokens", movie = movie.name.as_str()).entered();
                    gui.pump_tokens(pump_dt, || tree.lock(), |t, path| t.walk(path));
                    if movie.name == "quickbar" {
                        keep.quickbar.refresh(&tree, gui, keep.pointer.front() == Some(i));
                    }
                    if keep.just_started[i] && is_loading_cover_movie(&movie.name) {
                        for _ in 0..LOAD_INTRO_WARMUP_STEPS {
                            gui.tick(LOAD_INTRO_STEP_MS);
                        }
                        gui.pump_tokens(0.0, || tree.lock(), |t, path| t.walk(path));
                    }
                    paperdoll_refresh = true;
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
                    &movie.loaded_stem,
                    movie.started,
                    gui,
                    &tree,
                    &mut keep.map_batch,
                    suppress_pause_indicator,
                );
            }
            // A travel's leg: the load's step 7 asks the world map's movie whether it is still travelling and
            // animating its route (`GUIWorldMap::PollTravelDone` 0x0072EDC0, WorldMap.as's `GetTravelling` and
            // `GetAnimating`), which core's `travel` answers. Asked after Phase 2's calls, so the answers
            // follow the last `AreaLoadedNotify` as the exe's poll, which makes the three calls together, has them.
            if movie.name == "worldmap" && tree.lock().map_leg != paragon_core::gui::panels::world_map::Leg::None {
                let travelling = matches!(gui.invoke("WorldMap", "GetTravelling", &[]), ExternalValue::Bool(true));
                let animating = matches!(gui.invoke("WorldMap", "GetAnimating", &[]), ExternalValue::Bool(true));
                tree.lock().map_motion = Some((travelling, animating));
            }
            input::external_drag(&tree, &movie.name, gui, cursor);
            for line in gui.take_traces() {
                debug!("gui {} trace: {line}", movie.name);
            }
            if !keep.outro_done[i] && drawn_in_loading(&movie.name, loading_task, loading_cover) {
                movie.draw(&shared, i, keep.view_updated[i], paperdoll_refresh);
            } else {
                shared.0.frames.lock().unwrap()[i] = None;
            }
        }
        // Phase 4: deliver any sounds, callbacks, or stops queued by token callbacks during Phase 3.
        for row in tree.lock().gui_sounds.drain(..) {
            sounds.push(row, "Click");
        }
        updates::deliver_callbacks(&tree, movies, &mut keep.invokes, &mut keep.pointer, at, &mut []);
        true
    };
    drop(lending);
    ime_messages.clear();
    let ime_target = if stepped {
        active_ime_target(movies, &keep.open, keep.pointer.front())
    } else {
        None
    };
    if let Ok(window) = windows.single_mut(world) {
        let logical = ime_target.map(|pos| ime_logical_position(pos, view_x, size, &window));
        sync_window_ime(window, logical);
    }
    world.resource_mut::<GuiTaken>().set_if_neq(taken);
    sync_movie_textures(world, movies, &shared, view, loading_task, loading_cover);
    if stepped {
        updates::publish(world, movies, keep);
    }
}

/// Level-triggered reconciliation between host `want_open` (`tree.controller.radial_open`) and Flash's
/// `RadialQuickbar.s_bVisible`, invoking `SafeShowRadialQuickbar` / `SafeHideRadialQuickbar` only when they differ.
fn sync_radial_quickbar(
    movies: &mut Movies,
    open: &[bool],
    touched: &mut [bool],
    want_open: bool,
    radial_toggle: bool,
) {
    let Some((idx, movie)) = movies
        .list
        .iter_mut()
        .enumerate()
        .find(|(i, m)| m.name == "radialquickbar" && m.started && (!want_open || open.get(*i) == Some(&true)))
    else {
        return;
    };
    let Some(gui) = movie.gui.as_mut().filter(|g| g.is_ready()) else {
        return;
    };
    let is_visible = matches!(gui.get_variable("RadialQuickbar.s_bVisible"), ExternalValue::Bool(true));
    if want_open == is_visible {
        return;
    }
    gui.set_variable(
        "_root.RadialQuickbar_mc.m_bIsToggle",
        ExternalValue::Bool(radial_toggle),
    );
    let method = if want_open {
        "SafeShowRadialQuickbar"
    } else {
        "SafeHideRadialQuickbar"
    };
    gui.invoke("RadialQuickbarScene", method, &[]);
    touched[idx] = true;
}

/// Returns `RadialQuickbar.s_bVisible` if the movie is started, open, and ready.
fn radial_quickbar_visible(movies: &mut Movies, open: &[bool]) -> Option<bool> {
    let (_, movie) = movies
        .list
        .iter_mut()
        .enumerate()
        .find(|(i, m)| m.name == "radialquickbar" && m.started && open.get(*i) == Some(&true))?;
    let gui = movie.gui.as_mut().filter(|g| g.is_ready())?;
    Some(matches!(
        gui.get_variable("RadialQuickbar.s_bVisible"),
        ExternalValue::Bool(true)
    ))
}

/// Delivers native Scaleform `_global.Gamepad` button events to the frontmost open movie that registered via
/// `EnableGamepadEvents` (cascading `ForwardGamepadInput` to lower listening movies, and invoking
/// `RadialQuickbarScene.DoAction` when `radialquickbar` forwards `BOTTOM_ACTION`).
/// When in gamepad mode over vanilla PC front-end screens that do not register `_global.Gamepad` (`startmenu2`,
/// `newgame`), drives their native button clips (`StartMenu.ms_StartMenuButtons.*`, `GameButton*_mc`) directly so
/// controller navigation works on unmodded front-end movies.
#[expect(
    clippy::too_many_arguments,
    reason = "coordinates movies, focus nav, bridge, and frame gamepad state"
)]
fn deliver_gamepad_input(
    movies: &mut Movies,
    open: &[bool],
    touched: &mut [bool],
    front_end_nav: &mut FrontEndGamepadNav,
    gamepad_bridge: Option<&crate::input::controller::GamepadGuiBridge>,
    gamepad_mode: bool,
    events: &[paragon_core::gui::controller::GamepadMovieEvent],
    radial_page: i32,
) {
    use paragon_core::gui::controller::{button_id, event_type};

    // Keep `RadialQuickbar.m_BMPage` synchronized with the Right Trigger Battle Menu page (`0` = slots 1..3,
    // `1` = slots 4..6) before delivering button events so radial ability assignment (`s_bIsAssigning`) maps
    // X/Y/B to the visible slot trio.
    if let Some((idx, movie)) = movies
        .list
        .iter_mut()
        .enumerate()
        .find(|(i, m)| m.name == "radialquickbar" && m.started && open.get(*i) == Some(&true))
        && let Some(gui) = movie.gui.as_mut().filter(|g| g.is_ready())
    {
        let want_bm_page = f64::from(radial_page);
        if matches!(
            gui.get_variable("RadialQuickbar.m_BMPage"),
            ExternalValue::Number(cur) if cur != want_bm_page
        ) {
            gui.invoke("RadialQuickbar", "BMTogglePage", &[]);
            touched[idx] = true;
        }
    }

    let start_menu_open = movies
        .list
        .iter()
        .enumerate()
        .any(|(i, m)| open.get(i) == Some(&true) && m.name == "startmenu2");
    if !start_menu_open {
        front_end_nav.remembered_start_menu_clip.clear();
        front_end_nav.module_list_clip.clear();
        front_end_nav.remembered_module_list_clip.clear();
    }
    let new_game_open = movies
        .list
        .iter()
        .enumerate()
        .any(|(i, m)| open.get(i) == Some(&true) && m.name == "newgame");
    if !new_game_open {
        front_end_nav.remembered_new_game_clip.clear();
    }

    if !gamepad_mode {
        clear_front_end_focus(movies, open, touched, front_end_nav);
        sync_front_end_mouse_hover(movies, open, front_end_nav);
        return;
    }
    if gamepad_bridge.is_some_and(crate::input::controller::GamepadGuiBridge::take_locked) {
        return;
    }

    // Collect open, started, ready movies that registered `EnableGamepadEvents`, ordered front to back.
    let listeners: Vec<usize> = (0..movies.list.len())
        .rev()
        .filter(|&i| {
            open.get(i) == Some(&true)
                && movies.list[i].started
                && movies.list[i].gui.as_ref().is_some_and(Gui::is_ready)
                && gamepad_bridge.is_some_and(|gb| gb.has_listener(&movies.list[i].name))
        })
        .collect();

    if !listeners.is_empty() {
        clear_front_end_focus(movies, open, touched, front_end_nav);
        if events.is_empty() {
            return;
        }
        for &ev in events {
            for &target in &listeners {
                let is_radial = movies.list[target].name == "radialquickbar";
                let Some(gui) = movies.list[target].gui.as_mut() else {
                    continue;
                };
                if let Some(gb) = gamepad_bridge {
                    let _ = gb.take_forward();
                }
                gui.invoke(
                    "Gamepad",
                    "ReportGamepadEvent",
                    &[
                        ExternalValue::Number(f64::from(ev.button)),
                        ExternalValue::Number(f64::from(ev.event_type)),
                    ],
                );
                touched[target] = true;
                let forwarded = gamepad_bridge.is_some_and(crate::input::controller::GamepadGuiBridge::take_forward);
                if !forwarded {
                    break;
                }
                // Vanilla `RadialQuickbar.onButton` intentionally forwards `BottomAction` (A / Cross) back to the
                // engine so the host triggers `RadialQuickbarScene.DoAction()` instead of cascading to lower movies.
                if is_radial && ev.button == button_id::BOTTOM_ACTION && ev.event_type == event_type::PRESSED {
                    gui.invoke("RadialQuickbarScene", "DoAction", &[]);
                    touched[target] = true;
                    break;
                }
            }
        }
        return;
    }

    // Native host-driven navigation for vanilla PC front-end movies (`startmenu2`, `newgame`, `credits`)
    // that ship without `_global.Gamepad` listeners.
    let front_end_target = (0..movies.list.len()).rev().find(|&i| {
        open.get(i) == Some(&true)
            && movies.list[i].started
            && matches!(movies.list[i].name.as_str(), "startmenu2" | "newgame" | "credits")
            && movies.list[i].gui.as_ref().is_some_and(Gui::is_ready)
    });
    let Some(target) = front_end_target else {
        clear_front_end_focus(movies, open, touched, front_end_nav);
        return;
    };
    drive_front_end_gamepad(movies, open, touched, target, front_end_nav, events);
}

fn clear_front_end_focus(movies: &mut Movies, open: &[bool], touched: &mut [bool], nav: &mut FrontEndGamepadNav) {
    if nav.focused_clip.is_empty() && nav.module_list_clip.is_empty() {
        nav.movie.clear();
        return;
    }
    if let Some((idx, movie)) = movies
        .list
        .iter_mut()
        .enumerate()
        .find(|(i, m)| open.get(*i) == Some(&true) && m.name == nav.movie)
        && let Some(gui) = movie.gui.as_mut().filter(|g| g.is_ready())
    {
        if !nav.focused_clip.is_empty() {
            gui.invoke(&nav.focused_clip, "onRollOutHitArea", &[]);
            touched[idx] = true;
        }
        if !nav.module_list_clip.is_empty() {
            gui.invoke(&nav.module_list_clip, "onRollOutHitArea", &[]);
            touched[idx] = true;
        }
    }
    nav.movie.clear();
    nav.focused_clip.clear();
    nav.module_list_clip.clear();
}

fn clip_focusable(gui: &mut Gui, clip: &str) -> bool {
    if gui.get_variable(&format!("{clip}._visible")) != ExternalValue::Bool(true) {
        return false;
    }
    if gui.get_variable(&format!("{clip}.enabled")) == ExternalValue::Bool(false) {
        return false;
    }
    if gui.get_variable(&format!("{clip}.m_bPushButtonEnabled")) == ExternalValue::Bool(false) {
        return false;
    }
    true
}

/// Returns whether a BioWare `Behaviour.RollOver` button clip is currently hovered.
///
/// `DataType.MovieControllerBase.PlayForward()` sets `m_bBackwards = false` and immediately advances
/// `RollOver_mc._currentframe` past frame 1 (keeping `m_nTargetFrame = -1`), whereas unhovered buttons sit at frame 1
/// (`GotoAndStop(1)` or uninitialized) and rolled-out buttons set `m_bBackwards = true` via `PlayBackward()`.
fn clip_is_rolled_over(gui: &mut Gui, clip: &str) -> bool {
    if gui.get_variable(&format!("{clip}.m_RollOverMovie.m_bBackwards")) != ExternalValue::Bool(false) {
        return false;
    }
    matches!(
        gui.get_variable(&format!("{clip}.RollOver_mc._currentframe")),
        ExternalValue::Number(frame) if frame > 1.0
    )
}

const START_MENU_BUTTONS: [&str; 10] = [
    "ResumeButton",
    "NewGameButton",
    "LoadGameButton",
    "DownloadableContentButton",
    "ModuleButton",
    "ScreenshotsButton",
    "OptionsButton",
    "PluginSettingsButton",
    "CreditsButton",
    "QuitButton",
];
const NEW_GAME_BUTTON_NAMES: [&str; 2] = ["GameButton0_mc", "GameButton1_mc"];

fn start_menu_buttons(gui: &mut Gui) -> Vec<String> {
    let mut button_rows: Vec<(String, f64, usize)> = START_MENU_BUTTONS
        .iter()
        .enumerate()
        .filter_map(|(order, b)| {
            let clip = format!("StartMenu.ms_StartMenuButtons.{b}");
            if !clip_focusable(gui, &clip) {
                return None;
            }
            let y = match gui.get_variable(&format!("{clip}._y")) {
                ExternalValue::Number(v) => v,
                _ => order as f64 * 100.0,
            };
            Some((clip, y, order))
        })
        .collect();
    // Sort by live visual `_y` position so D-pad Up/Down strictly follows on-screen top-to-bottom order
    // (e.g. Load Game -> Other Campaigns -> Downloadable Content regardless of button declaration order).
    button_rows.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.2.cmp(&b.2)));
    button_rows.into_iter().map(|(clip, _, _)| clip).collect()
}

fn module_list_items(gui: &mut Gui) -> (Option<String>, Vec<String>) {
    let list_clip = gui.find_clip_path("Scrollable_mc");
    let mut rows: Vec<(String, f64)> = list_clip
        .as_deref()
        .map_or_default(|p| gui.child_clip_paths(p))
        .into_iter()
        .filter_map(|clip| {
            let ExternalValue::Number(order) = gui.get_variable(&format!("{clip}.ListItemIndex")) else {
                return None;
            };
            if !clip_focusable(gui, &clip) {
                return None;
            }
            Some((clip, order))
        })
        .collect();
    rows.sort_by(|a, b| a.1.total_cmp(&b.1));
    (list_clip, rows.into_iter().map(|(c, _)| c).collect())
}

fn new_game_buttons(gui: &mut Gui) -> Vec<String> {
    NEW_GAME_BUTTON_NAMES
        .iter()
        .filter_map(|name| {
            let clip = gui.find_clip_path(name)?;
            clip_focusable(gui, &clip).then_some(clip)
        })
        .collect()
}

/// Maps shared `OptionsMenu.ms_nCurrentTab` values (`0=Game, 2=Controls, 3=Audio, 4=Video, 1=Paragon`) to the
/// 0-based `OptionsMenu.OptionGroups` index in `gp_optionsmenu.gfx`.
fn options_tab_to_console_index(tab: i32) -> Option<usize> {
    match tab {
        0 => Some(0), // Game
        2 => Some(1), // Controls
        3 => Some(2), // Audio
        4 => Some(3), // Video (OnlineTab_mc relabeled by Ferelden on the Couch)
        1 => Some(4), // Paragon (ParagonTab_mc)
        _ => None,
    }
}

/// Maps shared `OptionsMenu.ms_nCurrentTab` values (`0=Game, 2=Controls, 3=Audio, 4=Video, 1=Paragon`) to the tab
/// button instance name inside `optionsmenu.gfx`'s `OptionTabsGroup_mc`.
fn options_tab_to_pc_clip(tab: i32) -> Option<&'static str> {
    match tab {
        0 => Some("GameTab_mc"),
        2 => Some("ControlsTab_mc"),
        3 => Some("AudioTab_mc"),
        4 => Some("VideoTab_mc"),
        1 => Some("OnlineTab_mc"),
        _ => None,
    }
}

/// Restores a captured `OptionsMenu.ms_nCurrentTab` after a PC <-> Console `optionsmenu` hot-swap once the newly
/// created movie's tab buttons have finished initializing.
fn sync_pending_options_tab(movies: &mut Movies, open: &[bool], touched: &mut [bool], pending: &mut Option<i32>) {
    let Some(tab) = *pending else {
        return;
    };
    let Some((i, movie)) = movies
        .list
        .iter_mut()
        .enumerate()
        .find(|(i, m)| open.get(*i) == Some(&true) && m.name == "optionsmenu")
    else {
        *pending = None;
        return;
    };
    let Some(gui) = movie.gui.as_mut().filter(|g| movie.started && g.is_ready()) else {
        return;
    };
    if movie.loaded_stem.eq_ignore_ascii_case("gp_optionsmenu") {
        let ExternalValue::Number(len) = gui.get_variable("_global.OptionsMenu.OptionGroups.length") else {
            return;
        };
        if len < 5.0
            || gui.get_variable("_global.OptionsMenu.OptionGroups.4.OnButtonAction") == ExternalValue::Undefined
        {
            return;
        }
        if let Some(target_idx) = options_tab_to_console_index(tab) {
            for _ in 0..target_idx {
                gui.invoke("_global.OptionsMenu", "SelectNextNode", &[ExternalValue::Number(2.0)]);
            }
            touched[i] = true;
        }
        *pending = None;
    } else if let Some(tab_clip) = options_tab_to_pc_clip(tab) {
        let Some(clip_path) = gui.find_clip_path(tab_clip) else {
            return;
        };
        if gui.get_variable(&format!("{clip_path}.OnButtonAction")) == ExternalValue::Undefined {
            return;
        }
        if tab != 0 {
            gui.invoke(&clip_path, "SimulateButtonPush", &[]);
            touched[i] = true;
        }
        *pending = None;
    } else {
        *pending = None;
    }
}

/// Tracks the currently mouse-hovered (or selected) item on shared front-end menus (`startmenu2`, `newgame`) while in
/// mouse mode so switching back to controller starts seamlessly from that item rather than an older controller slot.
fn sync_front_end_mouse_hover(movies: &mut Movies, open: &[bool], nav: &mut FrontEndGamepadNav) {
    let target = (0..movies.list.len()).rev().find(|&i| {
        open.get(i) == Some(&true)
            && movies.list[i].started
            && matches!(movies.list[i].name.as_str(), "startmenu2" | "newgame")
            && movies.list[i].gui.as_ref().is_some_and(Gui::is_ready)
    });
    let Some(target) = target else { return };
    let movie_name = movies.list[target].name.clone();
    let Some(gui) = movies.list[target].gui.as_mut() else {
        return;
    };
    match movie_name.as_str() {
        "startmenu2" => {
            if gui.get_variable("StartMenu.ms_StartMenuButtons._visible") == ExternalValue::Bool(true) {
                nav.remembered_module_list_clip.clear();
                let buttons = start_menu_buttons(gui);
                if let Some(hovered) = buttons.into_iter().find(|clip| clip_is_rolled_over(gui, clip)) {
                    nav.remembered_start_menu_clip = hovered;
                }
            } else if matches!(
                gui.get_variable("SceneManager.sm_sCurrentSceneName"),
                ExternalValue::String(ref scene) if scene == "ModuleList"
            ) {
                let is_credits = gui.get_variable("StartMenu.ms_CreditsList") == ExternalValue::Bool(true);
                let (_, items) = module_list_items(gui);
                let hovered = items.iter().find(|clip| clip_is_rolled_over(gui, clip)).or_else(|| {
                    (!is_credits)
                        .then(|| {
                            items
                                .iter()
                                .find(|clip| gui.invoke(clip, "IsSelected", &[]) == ExternalValue::Bool(true))
                        })
                        .flatten()
                });
                if let Some(clip) = hovered {
                    nav.remembered_module_list_clip = clip.clone();
                }
            } else {
                nav.remembered_module_list_clip.clear();
            }
        }
        "newgame" => {
            let buttons = new_game_buttons(gui);
            if let Some(hovered) = buttons.into_iter().find(|clip| clip_is_rolled_over(gui, clip)) {
                nav.remembered_new_game_clip = hovered;
            }
        }
        _ => {}
    }
}

/// Ensures `item_clip` is scrolled inside the visible viewport of a `Behaviour.Scrollable` list (`list_clip`).
fn scroll_list_clip_into_view(gui: &mut Gui, list_clip: &str, item_clip: &str) {
    let ExternalValue::Number(item_y) = gui.get_variable(&format!("{item_clip}._y")) else {
        return;
    };
    let item_h = match gui.get_variable(&format!("{item_clip}._height")) {
        ExternalValue::Number(h) if h > 0.0 => h,
        _ => 36.0,
    };
    let ExternalValue::Number(view_h) = gui.get_variable(&format!("{list_clip}.m_mcViewport._height")) else {
        return;
    };
    let ExternalValue::Number(scroll_y) = gui.invoke(&format!("{list_clip}.YPosition"), "GetValue", &[]) else {
        return;
    };
    let target_y = if item_y < scroll_y {
        Some(item_y.max(0.0))
    } else if item_y + item_h > scroll_y + view_h {
        Some((item_y + item_h - view_h).max(0.0))
    } else {
        None
    };
    if let Some(y) = target_y {
        gui.invoke(
            &format!("{list_clip}.YPosition"),
            "SetIntValue",
            &[ExternalValue::Number(y.round())],
        );
    }
}

fn drive_front_end_gamepad(
    movies: &mut Movies,
    open: &[bool],
    touched: &mut [bool],
    target: usize,
    nav: &mut FrontEndGamepadNav,
    events: &[paragon_core::gui::controller::GamepadMovieEvent],
) {
    use paragon_core::gui::controller::{button_id, event_type};

    let movie_name = movies.list[target].name.clone();
    if nav.movie != movie_name {
        clear_front_end_focus(movies, open, touched, nav);
        nav.movie = movie_name.clone();
    }
    let Some(gui) = movies.list[target].gui.as_mut() else {
        return;
    };

    match movie_name.as_str() {
        "startmenu2" => {
            let main_visible = gui.get_variable("StartMenu.ms_StartMenuButtons._visible") == ExternalValue::Bool(true);
            if main_visible {
                nav.module_list_clip.clear();
                nav.remembered_module_list_clip.clear();
                let buttons = start_menu_buttons(gui);
                if buttons.is_empty() {
                    return;
                }
                let mut current = buttons.iter().position(|c| c == &nav.focused_clip);
                if current.is_none() {
                    let restore = buttons
                        .iter()
                        .position(|c| c == &nav.remembered_start_menu_clip)
                        .unwrap_or(0);
                    for (i, clip) in buttons.iter().enumerate() {
                        if i != restore {
                            gui.invoke(clip, "onRollOutHitArea", &[]);
                        }
                    }
                    nav.focused_clip = buttons[restore].clone();
                    nav.remembered_start_menu_clip = nav.focused_clip.clone();
                    gui.invoke(&nav.focused_clip, "onRollOverHitArea", &[]);
                    touched[target] = true;
                    current = Some(restore);
                }
                let mut idx = current.unwrap_or(0);
                for &ev in events {
                    let pressed_or_repeat = ev.event_type != event_type::RELEASED;
                    match ev.button {
                        button_id::DPAD_UP | button_id::LEFT_THUMB_UP if pressed_or_repeat => {
                            let next = if idx == 0 { buttons.len() - 1 } else { idx - 1 };
                            if next != idx {
                                gui.invoke(&buttons[idx], "onRollOutHitArea", &[]);
                                idx = next;
                                nav.focused_clip = buttons[idx].clone();
                                nav.remembered_start_menu_clip = nav.focused_clip.clone();
                                gui.invoke(&nav.focused_clip, "onRollOverHitArea", &[]);
                                touched[target] = true;
                            }
                        }
                        button_id::DPAD_DOWN | button_id::LEFT_THUMB_DOWN if pressed_or_repeat => {
                            let next = (idx + 1) % buttons.len();
                            if next != idx {
                                gui.invoke(&buttons[idx], "onRollOutHitArea", &[]);
                                idx = next;
                                nav.focused_clip = buttons[idx].clone();
                                nav.remembered_start_menu_clip = nav.focused_clip.clone();
                                gui.invoke(&nav.focused_clip, "onRollOverHitArea", &[]);
                                touched[target] = true;
                            }
                        }
                        button_id::BOTTOM_ACTION if ev.event_type == event_type::PRESSED => {
                            gui.invoke(&buttons[idx], "SimulateButtonPush", &[]);
                            touched[target] = true;
                        }
                        _ => {}
                    }
                }
            } else {
                if !nav.focused_clip.is_empty() {
                    gui.invoke(&nav.focused_clip, "onRollOutHitArea", &[]);
                    nav.focused_clip.clear();
                    touched[target] = true;
                }
                // Other Campaigns (`ms_CreditsList == false`) and the Credits picker (`ms_CreditsList == true`)
                // both run inside `startmenu2.gfx`'s `ModuleList` scene.
                let in_module_list = matches!(
                    gui.get_variable("SceneManager.sm_sCurrentSceneName"),
                    ExternalValue::String(ref scene) if scene == "ModuleList"
                );
                if !in_module_list {
                    nav.module_list_clip.clear();
                    nav.remembered_module_list_clip.clear();
                    return;
                }
                let is_credits = gui.get_variable("StartMenu.ms_CreditsList") == ExternalValue::Bool(true);
                let (list_clip, items) = module_list_items(gui);
                let mut current = items.iter().position(|c| c == &nav.module_list_clip);
                if current.is_none() && !items.is_empty() {
                    let restore = items
                        .iter()
                        .position(|c| c == &nav.remembered_module_list_clip)
                        .unwrap_or(0);
                    nav.module_list_clip = items[restore].clone();
                    nav.remembered_module_list_clip = nav.module_list_clip.clone();
                    if is_credits {
                        // In Credits mode, `ModuleButton.OnButtonAction` immediately launches credits on `Select()`,
                        // so use rollover focus and only activate on A.
                        for (i, clip) in items.iter().enumerate() {
                            if i != restore {
                                gui.invoke(clip, "onRollOutHitArea", &[]);
                            }
                        }
                        gui.invoke(&nav.module_list_clip, "onRollOverHitArea", &[]);
                    } else {
                        // In Other Campaigns mode, `Select()` highlights the campaign, sets `StartMenu.SelectedModule`,
                        // and populates the description panel; A then invokes `StartMenu.Play()`.
                        gui.invoke(&nav.module_list_clip, "Select", &[]);
                    }
                    if let Some(list_path) = list_clip.as_deref() {
                        scroll_list_clip_into_view(gui, list_path, &nav.module_list_clip);
                    }
                    touched[target] = true;
                    current = Some(restore);
                }
                let mut idx = current.unwrap_or(0);
                for &ev in events {
                    let pressed_or_repeat = ev.event_type != event_type::RELEASED;
                    match ev.button {
                        button_id::DPAD_UP | button_id::LEFT_THUMB_UP if pressed_or_repeat && !items.is_empty() => {
                            let next = if idx == 0 { items.len() - 1 } else { idx - 1 };
                            if next != idx {
                                if is_credits {
                                    gui.invoke(&items[idx], "onRollOutHitArea", &[]);
                                }
                                idx = next;
                                nav.module_list_clip = items[idx].clone();
                                nav.remembered_module_list_clip = nav.module_list_clip.clone();
                                if is_credits {
                                    gui.invoke(&nav.module_list_clip, "onRollOverHitArea", &[]);
                                } else {
                                    gui.invoke(&nav.module_list_clip, "Select", &[]);
                                }
                                if let Some(list_path) = list_clip.as_deref() {
                                    scroll_list_clip_into_view(gui, list_path, &nav.module_list_clip);
                                }
                                touched[target] = true;
                            }
                        }
                        button_id::DPAD_DOWN | button_id::LEFT_THUMB_DOWN if pressed_or_repeat && !items.is_empty() => {
                            let next = (idx + 1) % items.len();
                            if next != idx {
                                if is_credits {
                                    gui.invoke(&items[idx], "onRollOutHitArea", &[]);
                                }
                                idx = next;
                                nav.module_list_clip = items[idx].clone();
                                nav.remembered_module_list_clip = nav.module_list_clip.clone();
                                if is_credits {
                                    gui.invoke(&nav.module_list_clip, "onRollOverHitArea", &[]);
                                } else {
                                    gui.invoke(&nav.module_list_clip, "Select", &[]);
                                }
                                if let Some(list_path) = list_clip.as_deref() {
                                    scroll_list_clip_into_view(gui, list_path, &nav.module_list_clip);
                                }
                                touched[target] = true;
                            }
                        }
                        button_id::BOTTOM_ACTION if ev.event_type == event_type::PRESSED => {
                            if is_credits {
                                if let Some(clip) = items.get(idx) {
                                    gui.invoke(clip, "SimulateButtonPush", &[]);
                                    touched[target] = true;
                                }
                            } else {
                                gui.invoke("StartMenu", "Play", &[]);
                                touched[target] = true;
                            }
                        }
                        button_id::RIGHT_ACTION if ev.event_type == event_type::PRESSED => {
                            if is_credits && !nav.module_list_clip.is_empty() {
                                gui.invoke(&nav.module_list_clip, "onRollOutHitArea", &[]);
                            }
                            nav.module_list_clip.clear();
                            nav.remembered_module_list_clip.clear();
                            gui.invoke("StartMenu", "Back", &[]);
                            touched[target] = true;
                        }
                        _ => {}
                    }
                }
            }
        }
        "newgame" => {
            // `GameButton0_mc` (Origins), `GameButton1_mc` (Awakening), and `CloseButton_mc` live inside unnamed
            // container sprites in `newgame.gfx`; resolve their live paths dynamically.
            let buttons = new_game_buttons(gui);
            if buttons.is_empty() {
                return;
            }
            let mut current = buttons.iter().position(|c| c == &nav.focused_clip);
            if current.is_none() {
                let restore = buttons
                    .iter()
                    .position(|c| c == &nav.remembered_new_game_clip)
                    .unwrap_or(0);
                for (i, clip) in buttons.iter().enumerate() {
                    if i != restore {
                        gui.invoke(clip, "onRollOutHitArea", &[]);
                    }
                }
                nav.focused_clip = buttons[restore].clone();
                nav.remembered_new_game_clip = nav.focused_clip.clone();
                gui.invoke(&nav.focused_clip, "onRollOverHitArea", &[]);
                touched[target] = true;
                current = Some(restore);
            }
            let mut idx = current.unwrap_or(0);
            for &ev in events {
                let pressed_or_repeat = ev.event_type != event_type::RELEASED;
                match ev.button {
                    button_id::DPAD_LEFT
                    | button_id::LEFT_THUMB_LEFT
                    | button_id::DPAD_UP
                    | button_id::LEFT_THUMB_UP
                        if pressed_or_repeat =>
                    {
                        let next = if idx == 0 { buttons.len() - 1 } else { idx - 1 };
                        if next != idx {
                            gui.invoke(&buttons[idx], "onRollOutHitArea", &[]);
                            idx = next;
                            nav.focused_clip = buttons[idx].clone();
                            nav.remembered_new_game_clip = nav.focused_clip.clone();
                            gui.invoke(&nav.focused_clip, "onRollOverHitArea", &[]);
                            touched[target] = true;
                        }
                    }
                    button_id::DPAD_RIGHT
                    | button_id::LEFT_THUMB_RIGHT
                    | button_id::DPAD_DOWN
                    | button_id::LEFT_THUMB_DOWN
                        if pressed_or_repeat =>
                    {
                        let next = (idx + 1) % buttons.len();
                        if next != idx {
                            gui.invoke(&buttons[idx], "onRollOutHitArea", &[]);
                            idx = next;
                            nav.focused_clip = buttons[idx].clone();
                            nav.remembered_new_game_clip = nav.focused_clip.clone();
                            gui.invoke(&nav.focused_clip, "onRollOverHitArea", &[]);
                            touched[target] = true;
                        }
                    }
                    button_id::BOTTOM_ACTION if ev.event_type == event_type::PRESSED => {
                        gui.invoke(&buttons[idx], "SimulateButtonPush", &[]);
                        touched[target] = true;
                    }
                    button_id::RIGHT_ACTION if ev.event_type == event_type::PRESSED => {
                        if let Some(close) = gui.find_clip_path("CloseButton_mc") {
                            gui.invoke(&close, "SimulateButtonPush", &[]);
                            touched[target] = true;
                        }
                    }
                    _ => {}
                }
            }
        }
        "credits" => {
            for &ev in events {
                if matches!(
                    ev.button,
                    button_id::RIGHT_ACTION | button_id::BOTTOM_ACTION | button_id::START
                ) && ev.event_type == event_type::PRESSED
                {
                    gui.invoke("Credits", "HideGUI", &[]);
                    touched[target] = true;
                }
            }
        }
        _ => {}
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

/// Restores full-stage coverage on Frame 1's `blackbackground_mc` and suppresses Ferelden-on-the-Couch's
/// `_root.GPBackdrop_mc` (created at AS2 depth `-16000`, which is above timeline depths `1..265` = `-16383..-16119`
/// and paints opaque black over the right half of the screen). A no-op on untouched vanilla `gp_chargen.gfx`.
fn restore_chargen_backdrop(gui: &mut Gui, own: (u32, u32)) {
    gui.enforce_variable("_root.GPBackdrop_mc._visible", ExternalValue::Bool(false));
    if !matches!(
        gui.get_variable("SceneManager.sm_sCurrentSceneName"),
        ExternalValue::String(ref scene) if scene == "CharacterGeneration"
    ) {
        return;
    }
    let Some(bg) = gui.find_clip_path("blackbackground_mc") else {
        return;
    };
    if !matches!(
        gui.get_variable(&format!("{bg}.m_fInitialWidthRatio")),
        ExternalValue::Undefined
    ) {
        return;
    }
    gui.enforce_variable(&format!("{bg}._visible"), ExternalValue::Bool(true));
    if let (ExternalValue::Number(sw), ExternalValue::Number(sh)) =
        (gui.get_variable("Stage.width"), gui.get_variable("Stage.height"))
        && sw > 0.0
        && sh > 0.0
    {
        let ox = (f64::from(own.0) - sw) * 0.5;
        let oy = (f64::from(own.1) - sh) * 0.5;
        gui.enforce_variable(&format!("{bg}._x"), ExternalValue::Number(ox));
        gui.enforce_variable(&format!("{bg}._y"), ExternalValue::Number(oy));
        gui.enforce_variable(&format!("{bg}._width"), ExternalValue::Number(sw));
        gui.enforce_variable(&format!("{bg}._height"), ExternalValue::Number(sh));
    }
}

/// Console TV safe-zone fraction matching BioWare's console `.gfx` `SceneManager.SetSafeZone(0.85)` (7.5% margin).
const CONSOLE_SAFE_ZONE: f64 = 0.85;

fn sync_floaty_stage(gui: &mut paragon_gui::player::Gui, tree: &SharedTree) {
    if let (ExternalValue::Number(w), ExternalValue::Number(h)) =
        (gui.get_variable("Stage.width"), gui.get_variable("Stage.height"))
        && w > 0.0
        && h > 0.0
    {
        tree.lock().floaty_stage = Some((w as f32, h as f32));
    }
}

fn update_movie_layouts(movie_name: &str, gui: &mut paragon_gui::player::Gui, tree: &SharedTree) {
    let use_console_margin = tree.lock().controller.console_ui_active()
        && !matches!(
            movie_name,
            "startmenu2" | "newgame" | "credits" | "floatylayer" | "tooltips"
        )
        && !is_loading_cover_movie(movie_name);
    let safe_zone = if use_console_margin { CONSOLE_SAFE_ZONE } else { 1.0 };
    gui.update_all_layouts(safe_zone);
    // Console `gp_floatylayer.gfx` leaves `FloatyLayer.UpdateLayout` empty and never sends
    // `GUI.UpdateFloatyLayerStageSize`; sync `floaty_stage` directly from `Stage.width`/`Stage.height`
    // so `world_to_stage` matches `SetFloatyPosition` across resolutions, UI scales, and PC/console swaps.
    if movie_name == "floatylayer" {
        sync_floaty_stage(gui, tree);
    }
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
        movie_step_dt, tick_until_stopped, update_hud_kept_across_transition,
    };
    use paragon_core::gui::GameMode;
    use paragon_core::gui::mode_effects::LoadKind;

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
    fn movie_time_reaches_a_frame_boundary_without_losing_fractional_steps() {
        // Widening the seconds first leaves a 33 ms step just shy of 33. Truncating loses sub-ms steps.
        assert_eq!(super::movie_ms(0.033), 33.0);
        assert_eq!(super::movie_ms(0.0005), 0.5);
    }

    #[test]
    fn tick_until_stopped_halts_immediately_on_stop_and_never_exceeds_slice() {
        // Stops after reaching a simulated final outro frame on a 60 Hz movie (16.67 ms), never running a wrap slice.
        let frame_60hz = 1000.0 / 60.0;
        let mut elapsed_60 = 0.0;
        let mut calls_60 = 0;
        tick_until_stopped(50.0, OUTRO_STEP_SLICE_MS, |slice| {
            assert!(slice <= OUTRO_STEP_SLICE_MS + 1e-9);
            elapsed_60 += slice;
            calls_60 += 1;
            elapsed_60 >= frame_60hz - 1e-6
        });
        assert_eq!(calls_60, 2);
        assert!((elapsed_60 - frame_60hz).abs() < 1e-6);

        // Stops after reaching a simulated final outro frame on a 30 Hz movie (33.33 ms), never running a wrap slice.
        let mut elapsed = 0.0;
        let mut calls = 0;
        tick_until_stopped(83.33, OUTRO_STEP_SLICE_MS, |slice| {
            assert!(slice <= OUTRO_STEP_SLICE_MS + 1e-9);
            elapsed += slice;
            calls += 1;
            elapsed >= LOAD_INTRO_STEP_MS - 1e-6
        });
        assert_eq!(calls, 4);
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

    /// `GuiMovie::SetActive(false)` (0x00518CB0) hides a movie without altering `state` (`IsShown` 0x005184D0).
    /// A clicked movie that hides keeps `STATE_SHOWN`, allowing `SendMouseMoves` (0x00515680) to release
    /// `Pointer::capture` once buttons go up instead of permanently blocking 3D world clicks.
    #[test]
    fn hidden_loaded_movie_stays_shown_so_pointer_releases_capture() {
        use paragon_core::gui::pointer::{Pointer, STATE_FINISHED, STATE_SHOWN};

        let shown = super::movie_info_for("quickbar", true, false);
        assert_eq!(shown.state, STATE_SHOWN);
        let finished = super::movie_info_for("quickbar", true, true);
        assert_eq!(finished.state, STATE_FINISHED);
        let unloaded = super::movie_info_for("quickbar", false, false);
        assert_eq!(unloaded.state, 0);

        let mut pointer = Pointer::default();
        pointer.capture = Some(0);
        let infos = [shown];
        let _ = pointer.send_mouse_moves((10, 10), vec![], &infos, [false; 3]);
        assert_eq!(
            pointer.capture, None,
            "capture must clear when buttons release after hide"
        );
    }

    #[test]
    fn hidden_shown_movie_receives_sync_button_releases_without_new_presses() {
        use crate::ui::gui::movies::{Movie, Movies, sync_buttons};
        use paragon_core::gui::pointer::{ButtonCall, held_mask};
        use paragon_gui::player::Gui;

        let Some(device) = crate::ui::gui::frame::tests::movie_device() else {
            return;
        };
        let shared = crate::ui::gui::Shared::default();
        let img = paragon_assets::atlas::Image {
            width: 1,
            height: 1,
            rgba: vec![255; 4],
        };
        let swf = paragon_gui::smooth::image_as_swf(&img, 32, 32);
        let mut gui = Gui::on_device(
            device,
            &swf,
            "quickbar",
            (32, 32),
            Box::new(|_| None),
            None,
            &[],
            (shared.0.layers.clone(), 0),
        )
        .unwrap();
        gui.tick(0.0);
        assert!(gui.is_ready());

        let mut world = bevy::prelude::World::new();
        let mut movies = Movies::default();
        movies.list.push(Movie {
            name: "quickbar".into(),
            node: world.spawn_empty().id(),
            image: None,
            gui: Some(gui),
            size: (32, 32),
            scale: 1.0,
            own: (32, 32),
            elapsed: 0.0,
            time_scale: std::sync::Arc::new(std::sync::Mutex::new(paragon_core::gui::system::GUI_MOVIE_TIME_SCALE)),
            started: true,
            double: [false; 3],
            held: [true, false, false],
            picture_bound: false,
            portraits_bound: Default::default(),
            token_accum: 0.0,
            drawn: false,
            drawn_over: false,
            outro_played: false,
            finished: false,
            hid: true,
            last_hit: None,
            mod_movie: None,
            loaded_stem: String::new(),
            loaded_platform: "",
            loaded_overlay_generation: 0,
            loaded_font_scale: paragon_plugin::gui::UiFontScale::DEFAULT,
            dormant: None,
        });

        // 1 button still held (even while another button presses): no release yet -> returns None.
        assert!(super::sync_call_target(&mut movies, &[false], 0, [true, false, true]).is_none());
        assert_eq!(movies.list[0].held, [true, false, false]);

        // 1 button released -> returns [false; 3] and clears held/double.
        let (movie, down) = super::sync_call_target(&mut movies, &[false], 0, [false, false, false]).unwrap();
        assert_eq!(down, [false; 3]);
        let gui = movie.gui.as_mut().unwrap();
        sync_buttons(gui, &mut movie.held, &mut movie.double, down, (12.0, 14.0));
        assert_eq!((movie.held, movie.double), ([false; 3], [false; 3]));

        // 2 buttons held (left + right) and 1 released (left released while right stays down):
        // must return [false; 3] so `pointer::sync_buttons` releases left without emitting a spurious
        // `Down(right)` after zeroing `held_mask`.
        movies.list[0].held = [true, true, false];
        let (movie, down) = super::sync_call_target(&mut movies, &[false], 0, [false, false, true]).unwrap();
        assert_eq!(down, [false; 3]);
        let mask = held_mask(movie.held, movie.double);
        assert_eq!(
            paragon_core::gui::pointer::sync_buttons(mask, down),
            vec![ButtonCall::Up(0)],
            "releasing left on a hidden movie holding left+right must not emit a spurious Down(right)"
        );
        let gui = movie.gui.as_mut().unwrap();
        sync_buttons(gui, &mut movie.held, &mut movie.double, down, (12.0, 14.0));
        assert_eq!((movie.held, movie.double), ([false; 3], [false; 3]));

        // Double-click button held (middle) and released while left+right are down -> returns [false; 3].
        movies.list[0].double = [false, false, true];
        assert!(super::sync_call_target(&mut movies, &[false], 0, [true, true, true]).is_none());
        let (_, down) = super::sync_call_target(&mut movies, &[false], 0, [true, false, true]).unwrap();
        assert_eq!(down, [false; 3]);
        movies.list[0].double = [false; 3];

        // Open movies receive the full `down` state untouched.
        let (_, down) = super::sync_call_target(&mut movies, &[true], 0, [false, false, true]).unwrap();
        assert_eq!(down, [false, false, true]);

        // Once no buttons are held (or if finished), hidden movies are skipped.
        assert!(super::sync_call_target(&mut movies, &[false], 0, [true, false, false]).is_none());
        movies.list[0].held[0] = true;
        movies.list[0].finished = true;
        assert!(super::sync_call_target(&mut movies, &[false], 0, [false; 3]).is_none());
    }

    #[test]
    fn token_pump_accumulator_sums_sub_30hz_frames_and_flushes_immediately_on_events() {
        use super::{TOKEN_PUMP_INTERVAL_SECS, take_token_pump_dt};

        // 60 Hz idle frames accumulate dt and flush once reaching the 30 Hz interval.
        let mut accum = 0.0;
        assert_eq!(take_token_pump_dt(&mut accum, 0.016, false), None);
        assert!((accum - 0.016).abs() < 1e-6);
        assert_eq!(take_token_pump_dt(&mut accum, 0.016, false), None);
        assert!((accum - 0.032).abs() < 1e-6);
        let pumped = take_token_pump_dt(&mut accum, 0.016, false).expect("flushes once >= 1/30 s");
        assert!(pumped >= TOKEN_PUMP_INTERVAL_SECS);
        assert!((pumped - 0.048).abs() < 1e-6);
        assert_eq!(accum, 0.0);

        // Immediate event (just_started / touched / stepped_frame) flushes accumulated + current dt at once.
        assert_eq!(take_token_pump_dt(&mut accum, 0.008, false), None);
        let flushed = take_token_pump_dt(&mut accum, 0.008, true).expect("immediate flush on event");
        assert!((flushed - 0.016).abs() < 1e-6);
        assert_eq!(accum, 0.0);

        // Immediate flush with zero dt still pumps (e.g. start_scene_from_game on frame 0).
        assert_eq!(take_token_pump_dt(&mut accum, 0.0, true), Some(0.0));
        assert_eq!(accum, 0.0);
    }

    /// A call without an argument and a posted stop for a name no movie bears are dropped rather than kept in
    /// `tree.invokes` for good.
    #[test]
    fn deliver_callbacks_drops_calls_and_stops_for_a_name_no_movie_bears() {
        use crate::ui::gui::SharedTree;
        use crate::ui::gui::movies::Movies;
        use paragon_core::gui::pointer::Pointer;
        use paragon_core::gui::tree::Invoke;

        let tree = SharedTree::default();
        {
            let mut t = tree.lock();
            t.invokes.push(Invoke::new("worldmap", "WorldMap", "AreaLoadedNotify"));
            t.invokes.push(Invoke::new("Quickbar", "_root", "FinishSceneFromGame"));
        }
        let mut movies = Movies::default();
        let mut scratch = Vec::new();
        let mut pointer = Pointer::default();
        super::updates::deliver_callbacks(&tree, &mut movies, &mut scratch, &mut pointer, (0, 0), &mut []);
        assert!(tree.lock().invokes.is_empty());
    }

    /// A call into a movie that cannot take it yet waits for the movie instead of being lost, as a travel's
    /// `WorldMap.AreaLoadedNotify` must reach a map whose player is still loading: while the player loads, shown or
    /// hidden, and while the scene is open with the player made at the next step. It is dropped only when no movie of
    /// the name is loaded or coming: a closed scene, or one whose view failed.
    #[test]
    fn a_call_waits_for_a_movie_that_is_loading_or_about_to_be_made() {
        use super::updates::call_waits;

        assert!(call_waits(true, false, true), "the player is loading");
        assert!(call_waits(true, false, false), "a hidden movie's player is loading");
        assert!(
            call_waits(false, false, true),
            "the scene is open, its player not made yet"
        );
        assert!(!call_waits(false, false, false), "a closed scene");
        assert!(!call_waits(false, true, true), "a view that failed is not made again");
    }

    /// The calls that wait stay in `tree.invokes` in the order they were asked, matched to their movie whatever the
    /// name's case, while the ones for a closed scene's movie are dropped; and all of a movie's are dropped once its
    /// view has failed.
    #[test]
    fn deliver_callbacks_keeps_the_calls_for_an_opening_movie_in_order() {
        use crate::ui::gui::SharedTree;
        use crate::ui::gui::movies::{Movie, Movies};
        use paragon_core::gui::pointer::Pointer;
        use paragon_core::gui::tree::Invoke;

        let mut nodes = bevy::prelude::World::new();
        let mut movie = |name: &str| Movie {
            name: name.to_owned(),
            node: nodes.spawn_empty().id(),
            image: None,
            gui: None,
            size: (1024, 768),
            scale: 1.0,
            own: (1024, 768),
            elapsed: 0.0,
            time_scale: std::sync::Arc::new(std::sync::Mutex::new(paragon_core::gui::system::GUI_MOVIE_TIME_SCALE)),
            started: false,
            double: [false; 3],
            held: [false; 3],
            picture_bound: false,
            portraits_bound: Default::default(),
            token_accum: 0.0,
            drawn: false,
            drawn_over: false,
            outro_played: false,
            finished: false,
            hid: false,
            last_hit: None,
            mod_movie: None,
            loaded_stem: String::new(),
            loaded_platform: "",
            loaded_overlay_generation: 0,
            loaded_font_scale: paragon_plugin::gui::UiFontScale::DEFAULT,
            dormant: None,
        };
        let mut movies = Movies::default();
        movies.list.push(movie("bookfront"));
        movies.list.push(movie("bookback"));
        let tree = SharedTree::default();
        {
            let mut t = tree.lock();
            t.bookback.front_up = true;
            t.invokes.push(Invoke::new("BookFront", "Book", "First"));
            t.invokes.push(Invoke::new("bookback", "Book", "Closed"));
            t.invokes.push(Invoke::new("bookfront", "Book", "Second"));
        }
        let mut scratch = Vec::new();
        let mut pointer = Pointer::default();
        let waiting =
            |tree: &SharedTree| -> Vec<String> { tree.lock().invokes.iter().map(|call| call.method.clone()).collect() };
        super::updates::deliver_callbacks(&tree, &mut movies, &mut scratch, &mut pointer, (0, 0), &mut []);
        assert_eq!(waiting(&tree), ["First", "Second"]);
        assert!(scratch.is_empty());
        // `CreateView::make` marks a movie whose view failed as started with no player.
        movies.list[0].started = true;
        super::updates::deliver_callbacks(&tree, &mut movies, &mut scratch, &mut pointer, (0, 0), &mut []);
        assert!(waiting(&tree).is_empty());
    }

    #[test]
    fn sync_movie_portraits_unbinds_removed_and_replaced_targets_even_when_hidden() {
        use super::{PortraitTargets, sync_movie_portraits};
        use crate::ui::gui::movies::Movie;

        let Some(device) = crate::ui::gui::frame::tests::movie_device() else {
            return;
        };
        let shared = crate::ui::gui::Shared::default();
        let make_tex = |side: u32| {
            device
                .device
                .create_texture(&paragon_gui::player::wgpu::TextureDescriptor {
                    label: Some("test portrait"),
                    size: paragon_gui::player::wgpu::Extent3d {
                        width: side,
                        height: side,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: paragon_gui::player::wgpu::TextureDimension::D2,
                    format: paragon_gui::player::wgpu::TextureFormat::Rgba8Unorm,
                    usage: paragon_gui::player::wgpu::TextureUsages::TEXTURE_BINDING
                        | paragon_gui::player::wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                })
        };
        let img = paragon_assets::atlas::Image {
            width: 1,
            height: 1,
            rgba: vec![255; 4],
        };
        let swf = paragon_gui::smooth::image_as_swf(&img, 32, 32);
        let mut nodes = bevy::prelude::World::new();
        let mut gui = paragon_gui::player::Gui::on_device(
            device.clone(),
            &swf,
            "portraits",
            (32, 32),
            Box::new(|_| None),
            None,
            &[],
            (shared.0.layers.clone(), 0),
        )
        .unwrap();
        gui.tick(0.0);
        let mut movie = Movie {
            name: "portraits".into(),
            node: nodes.spawn_empty().id(),
            image: None,
            gui: Some(gui),
            size: (32, 32),
            scale: 1.0,
            own: (32, 32),
            elapsed: 0.0,
            time_scale: std::sync::Arc::new(std::sync::Mutex::new(paragon_core::gui::system::GUI_MOVIE_TIME_SCALE)),
            started: false,
            double: [false; 3],
            held: [false; 3],
            picture_bound: false,
            portraits_bound: Default::default(),
            token_accum: 0.0,
            drawn: false,
            drawn_over: false,
            outro_played: false,
            finished: false,
            hid: false,
            last_hit: None,
            mod_movie: None,
            loaded_stem: String::new(),
            loaded_platform: "",
            loaded_overlay_generation: 0,
            loaded_font_scale: paragon_plugin::gui::UiFontScale::DEFAULT,
            dormant: None,
        };
        let mut targets = PortraitTargets::default();
        targets.textures.insert("portrait_a0".into(), (1, 1, make_tex(64)));
        sync_movie_portraits(&mut movie, &targets, true);
        assert_eq!(movie.portraits_bound.get("portrait_a0"), Some(&(1, 1)));

        // Simulate window resize dropping portrait_a0 and adding portrait_a4 while movie is hidden.
        targets.textures.remove("portrait_a0");
        targets.textures.insert("portrait_a4".into(), (2, 2, make_tex(128)));
        sync_movie_portraits(&mut movie, &targets, false);
        assert!(
            !movie.portraits_bound.contains_key("portrait_a0"),
            "removed portrait must unbind immediately even on a hidden movie"
        );
        assert!(
            !movie.portraits_bound.contains_key("portrait_a4"),
            "hidden movie does not bind new portraits until open"
        );

        // Opening the movie binds the new resized portrait and rebinds if its generation changes.
        sync_movie_portraits(&mut movie, &targets, true);
        assert_eq!(movie.portraits_bound.get("portrait_a4"), Some(&(2, 2)));
        targets.textures.insert("portrait_a4".into(), (3, 3, make_tex(192)));
        sync_movie_portraits(&mut movie, &targets, true);
        assert_eq!(movie.portraits_bound.get("portrait_a4"), Some(&(3, 3)));

        // Rewriting pixels in-place (same generation, bumped draw_rev) notifies Ruffle to redraw.
        movie.gui.as_mut().unwrap().render();
        assert!(!movie.gui.as_ref().unwrap().needs_render());
        sync_movie_portraits(&mut movie, &targets, true);
        assert!(
            !movie.gui.as_ref().unwrap().needs_render(),
            "unchanged draw_rev must not dirty the movie"
        );
        targets.textures.get_mut("portrait_a4").unwrap().1 = 4;
        sync_movie_portraits(&mut movie, &targets, true);
        assert_eq!(movie.portraits_bound.get("portrait_a4"), Some(&(3, 4)));
        assert!(
            movie.gui.as_ref().unwrap().needs_render(),
            "bumped draw_rev must call mark_bitmaps_changed and dirty the movie"
        );
    }

    #[test]
    fn ime_logical_position_maps_pillarbox_render_scale_and_hidpi() {
        use bevy::prelude::{Vec2, Window};
        use bevy::window::WindowResolution;

        // 2560x1080 ultrawide at 1x scale, dialog pillarboxed at x=320.
        let win_uw = Window {
            resolution: WindowResolution::new(2560, 1080),
            ..Default::default()
        };
        assert_eq!(
            super::ime_logical_position((100.0, 80.0), 320, (2560, 1080), &win_uw),
            Vec2::new(420.0, 80.0)
        );

        // 3840x2160 HiDPI (2x -> logical 1920x1080) rendered natively at 3840x2160.
        let mut res_hidpi = WindowResolution::new(3840, 2160);
        res_hidpi.set_scale_factor_override(Some(2.0));
        let win_hidpi = Window {
            resolution: res_hidpi,
            ..Default::default()
        };
        assert_eq!(
            super::ime_logical_position((200.0, 160.0), 0, (3840, 2160), &win_hidpi),
            Vec2::new(100.0, 80.0)
        );

        // Same 3840x2160 HiDPI window with HD offscreen render scale (1920x1080): 1:1 with logical window coords.
        assert_eq!(
            super::ime_logical_position((200.0, 160.0), 0, (1920, 1080), &win_hidpi),
            Vec2::new(200.0, 160.0)
        );
    }

    #[test]
    fn sync_window_ime_toggles_and_updates_without_spurious_change_detection() {
        use bevy::prelude::{DetectChanges, Vec2, Window, World};

        let mut world = World::new();
        let entity = world.spawn(Window::default()).id();
        world.clear_trackers();

        // Staying disabled does not mark Window changed.
        super::sync_window_ime(world.get_mut::<Window>(entity).unwrap(), None);
        assert!(!world.get::<Window>(entity).unwrap().ime_enabled);
        assert!(!world.entity(entity).get_ref::<Window>().unwrap().is_changed());

        // Enabling IME sets ime_enabled and ime_position and marks Window changed once.
        super::sync_window_ime(world.get_mut::<Window>(entity).unwrap(), Some(Vec2::new(120.0, 240.0)));
        assert!(world.get::<Window>(entity).unwrap().ime_enabled);
        assert_eq!(
            world.get::<Window>(entity).unwrap().ime_position,
            Vec2::new(120.0, 240.0)
        );
        assert!(world.entity(entity).get_ref::<Window>().unwrap().is_changed());

        // Repeating the same (or sub-half-pixel jittered) position does not trigger Window change detection.
        world.clear_trackers();
        super::sync_window_ime(world.get_mut::<Window>(entity).unwrap(), Some(Vec2::new(120.2, 240.1)));
        assert!(!world.entity(entity).get_ref::<Window>().unwrap().is_changed());

        // Caret movement updates ime_position.
        super::sync_window_ime(world.get_mut::<Window>(entity).unwrap(), Some(Vec2::new(140.0, 240.0)));
        assert_eq!(
            world.get::<Window>(entity).unwrap().ime_position,
            Vec2::new(140.0, 240.0)
        );
        assert!(world.entity(entity).get_ref::<Window>().unwrap().is_changed());

        // Clearing focus turns IME off; staying off triggers no further changes.
        world.clear_trackers();
        super::sync_window_ime(world.get_mut::<Window>(entity).unwrap(), None);
        assert!(!world.get::<Window>(entity).unwrap().ime_enabled);
        assert!(world.entity(entity).get_ref::<Window>().unwrap().is_changed());

        world.clear_trackers();
        super::sync_window_ime(world.get_mut::<Window>(entity).unwrap(), None);
        assert!(!world.entity(entity).get_ref::<Window>().unwrap().is_changed());
    }

    #[test]
    fn active_ime_target_syncs_window_for_open_focused_movie_and_clears_on_blur_or_close() {
        use crate::ui::gui::movies::{Movie, Movies};
        use bevy::prelude::{Window, World};
        use bevy::window::WindowResolution;
        use paragon_gui::player::{ExternalValue, Gui};

        let Some(device) = crate::ui::gui::frame::tests::movie_device() else {
            return;
        };
        let shared = crate::ui::gui::Shared::default();
        let img = paragon_assets::atlas::Image {
            width: 1,
            height: 1,
            rgba: vec![255; 4],
        };
        let swf = paragon_gui::smooth::image_as_swf(&img, 400, 300);
        let mut world = World::new();
        let win_entity = world
            .spawn(Window {
                resolution: WindowResolution::new(400, 300),
                ..Default::default()
            })
            .id();
        let mut gui = Gui::on_device(
            device,
            &swf,
            "ime_sync",
            (400, 300),
            Box::new(|_| None),
            None,
            &[],
            (shared.0.layers.clone(), 0),
        )
        .unwrap();
        gui.tick(0.0);
        assert!(gui.is_ready());
        gui.invoke(
            "_root",
            "createTextField",
            &[
                ExternalValue::String("name".into()),
                ExternalValue::Number(1.0),
                ExternalValue::Number(80.0),
                ExternalValue::Number(40.0),
                ExternalValue::Number(160.0),
                ExternalValue::Number(24.0),
            ],
        );
        gui.set_variable("_root.name.type", ExternalValue::String("input".into()));

        let mut movies = Movies::default();
        movies.list.push(Movie {
            name: "chargen".into(),
            node: world.spawn_empty().id(),
            image: None,
            gui: Some(gui),
            size: (400, 300),
            scale: 1.0,
            own: (400, 300),
            elapsed: 0.0,
            time_scale: std::sync::Arc::new(std::sync::Mutex::new(paragon_core::gui::system::GUI_MOVIE_TIME_SCALE)),
            started: true,
            double: [false; 3],
            held: [false; 3],
            picture_bound: false,
            portraits_bound: Default::default(),
            token_accum: 0.0,
            drawn: false,
            drawn_over: false,
            outro_played: false,
            finished: false,
            hid: false,
            last_hit: None,
            mod_movie: None,
            loaded_stem: String::new(),
            loaded_platform: "",
            loaded_overlay_generation: 0,
            loaded_font_scale: paragon_plugin::gui::UiFontScale::DEFAULT,
            dormant: None,
        });

        let sync = |world: &mut World, movies: &Movies, open: &[bool], front: Option<usize>| {
            let target = super::active_ime_target(movies, open, front);
            let window = world.get_mut::<Window>(win_entity).unwrap();
            let logical = target.map(|pos| super::ime_logical_position(pos, 0, (400, 300), &window));
            super::sync_window_ime(window, logical);
        };

        // Unfocused input field keeps IME disabled.
        sync(&mut world, &movies, &[true], Some(0));
        assert!(!world.get::<Window>(win_entity).unwrap().ime_enabled);

        // Focusing the editable input field enables IME and positions the candidate box.
        movies.list[0].gui.as_mut().unwrap().invoke(
            "Selection",
            "setFocus",
            &[ExternalValue::String("_root.name".into())],
        );
        sync(&mut world, &movies, &[true], Some(0));
        assert!(world.get::<Window>(win_entity).unwrap().ime_enabled);
        let pos = world.get::<Window>(win_entity).unwrap().ime_position;
        assert!(pos.x > 0.0 && pos.y > 0.0, "unexpected IME position {pos:?}");

        // Closing the movie (open = false) turns IME off immediately.
        sync(&mut world, &movies, &[false], None);
        assert!(!world.get::<Window>(win_entity).unwrap().ime_enabled);

        // Reopening restores IME; blurring focus turns IME off again.
        sync(&mut world, &movies, &[true], Some(0));
        assert!(world.get::<Window>(win_entity).unwrap().ime_enabled);
        movies.list[0]
            .gui
            .as_mut()
            .unwrap()
            .invoke("Selection", "setFocus", &[ExternalValue::Null]);
        sync(&mut world, &movies, &[true], Some(0));
        assert!(!world.get::<Window>(win_entity).unwrap().ime_enabled);
    }

    #[test]
    fn clip_is_rolled_over_matches_bioware_movie_controller_states() {
        use paragon_gui::player::{ExternalValue, Gui};

        let Some(device) = crate::ui::gui::frame::tests::movie_device() else {
            return;
        };
        let shared = crate::ui::gui::Shared::default();
        let img = paragon_assets::atlas::Image {
            width: 1,
            height: 1,
            rgba: vec![255; 4],
        };
        let swf = paragon_gui::smooth::image_as_swf(&img, 64, 64);
        let mut gui = Gui::on_device(
            device,
            &swf,
            "rollover_test",
            (64, 64),
            Box::new(|_| None),
            None,
            &[],
            (shared.0.layers.clone(), 0),
        )
        .unwrap();
        gui.tick(0.0);
        assert!(gui.is_ready());

        // Construct a synthetic button clip matching BioWare's `Behaviour.RollOver` (with `RollOver_mc` as a plain
        // AS2 object exposing `_currentframe`, since `createEmptyMovieClip` has a read-only 1-frame timeline).
        gui.invoke(
            "_root",
            "createEmptyMovieClip",
            &[ExternalValue::String("Btn".into()), ExternalValue::Number(1.0)],
        );
        gui.invoke(
            "_root.Btn",
            "createEmptyMovieClip",
            &[
                ExternalValue::String("m_RollOverMovie".into()),
                ExternalValue::Number(1.0),
            ],
        );
        gui.set_variable(
            "_root.Btn.RollOver_mc",
            ExternalValue::Object(std::collections::BTreeMap::from([(
                "_currentframe".into(),
                ExternalValue::Number(1.0),
            )])),
        );

        // Uninitialized (frame 1, m_bBackwards undefined): not rolled over.
        assert!(!super::clip_is_rolled_over(&mut gui, "_root.Btn"));

        // `GotoAndStop(1)` state (m_bBackwards = false, _currentframe = 1): not rolled over.
        gui.set_variable("_root.Btn.m_RollOverMovie.m_bBackwards", ExternalValue::Bool(false));
        assert!(!super::clip_is_rolled_over(&mut gui, "_root.Btn"));

        // `PlayForward()` state (m_bBackwards = false, m_nTargetFrame = -1, _currentframe > 1): rolled over.
        gui.set_variable("_root.Btn.m_RollOverMovie.m_nTargetFrame", ExternalValue::Number(-1.0));
        gui.set_variable("_root.Btn.RollOver_mc._currentframe", ExternalValue::Number(5.0));
        assert!(super::clip_is_rolled_over(&mut gui, "_root.Btn"));

        // `PlayBackward()` state (m_bBackwards = true, still mid-animation at frame 5): not rolled over.
        gui.set_variable("_root.Btn.m_RollOverMovie.m_bBackwards", ExternalValue::Bool(true));
        assert!(!super::clip_is_rolled_over(&mut gui, "_root.Btn"));
    }
}
