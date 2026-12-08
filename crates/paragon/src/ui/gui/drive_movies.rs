//! The movies' drive each frame: the window's input given to them, their frames stepped, their calls served.

use crate::conversation::dialogue::talks::Talks;
use crate::ui::gui::lend::{Lend, Lending};
use crate::ui::gui::movies::{
    HUD, MovieView, Movies, PAPERDOLL_ART, blank_image, button_up, create_movie_view, play_outro_now, stop_movie,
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
use paragon_core::gui::screens::{hidden_not_closed, is_hud_movie};
use paragon_core::gui::tree::Invoke;
use paragon_gui::ime::{Message, ResultString};
use paragon_gui::keys;
use paragon_gui::keys::RawKey;
use paragon_gui::player::{ExternalValue, Gui};
use paragon_gui::pointer;
use paragon_gui::pointer::{ButtonCall, Call, HideCall, MovieInfo, Pointer, Viewport, ViewportCache};

mod input;
mod movie_view;
mod updates;

/// The most a frame steps the interface, in seconds: `IGraphicsInternal::UpdateFrame` (0x0052A470) gives `UpdateGUI`
/// the game's frame time where it is at most the double 0.10000000149011612 at 0x00AE7D70 (the compare at 0x0052A4B5),
/// else the float 0.1 at 0x00AE7BD8. The rest of UpdateFrame (the loading task's wait, the scenes' ticks, the physics
/// step and the render thread's) is Bevy's schedule.
const GUI_FRAME_STEP_LIMIT: f32 = 0.1;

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
    pointer: Pointer,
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
    illegal: String,
    button_events: Vec<(u8, bool)>,
    typed: Vec<char>,
    records: Vec<RawKey>,
    focus_events: Vec<bool>,
    ime_messages: Vec<(Message, ResultString)>,
    dragging: Vec<usize>,
    drag_sync: Vec<Call>,
    event_targets: Vec<Vec<usize>>,
    resized: Vec<(AssetId<Image>, (u32, u32))>,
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

fn drive_movies(
    world: &mut World,
    windows: &mut QueryState<&Window, With<PrimaryWindow>>,
    raw: &mut Raw,
    keep: &mut Kept,
    movies: &mut Movies,
) {
    let hud_was_closed = world.resource::<paragon_core::gui::Interface>().hud_closed;
    // The lists and `GUI.SelectedChar` set to what the views now hold, once a frame before any movie's observers look
    // (the tree's lists.rs): what changed tells the observers on its way.
    world.resource::<SharedTree>().lock().file_lists();
    // The party member whose portrait a left click landed on: the portrait's rollover wrote its id to
    // `GameModeExplore.GUITargetedPlayer` (Portrait.as:69-82), which the engine reads as the cursor's target; the click
    // selects it (Party::Select, Shift adds).
    let mut portrait_clicked: Option<u32> = None;
    let mut talk_asked: Option<u32> = None;
    world.resource_mut::<GuiTaken>().0 = false;
    let windows = windows.query(world);
    let Ok(window) = windows.single() else {
        return;
    };
    let size = (window.physical_width(), window.physical_height());
    if size.0 == 0 || size.1 == 0 {
        return;
    }
    // ResizeView uses the interface's rectangle. The data the movies observe stays the window's.
    let (view_x, view) = world.resource::<crate::render::pillarbox::Pillarbox>().interface(size);
    let delta = world.resource::<Time<Real>>().delta_secs();
    // After a long frame the interface's animation runs slower than real time rather than jumping.
    let dt = delta.min(GUI_FRAME_STEP_LIMIT);
    // The pointer: the window's, or what the remote control set (a test with no window to point at), in the interface's
    // rectangle (`MouseToViewport` 0x00510850); outside it, or with the pointer out of the window, there is none.
    let raw_pointer = world.resource::<GuiInput>().cursor.or_else(|| {
        window
            .physical_cursor_position()
            .map(|c| (f64::from(c.x), f64::from(c.y)))
    });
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
    let device = shared.0.device.lock().unwrap().clone();
    // The front screen: the last of the movies up that is not one of the HUD's; the message box's while one is up, and
    // never the popup layer's with none (its scene is up the whole run, core's `client_initialize_scenes`).
    let popup = tree.lock().popup;
    let popup_layer = paragon_core::gui::full_screen::Screen::PopupLayer.movie();
    let front = if popup {
        movies.0.iter().position(|m| m.name == popup_layer)
    } else {
        let t = tree.lock();
        movies
            .0
            .iter()
            .rposition(|m| !HUD.contains(&m.name.as_str()) && m.name != popup_layer && t.screen_open(&m.name))
    };
    // Snapshot before movie callbacks can change it, retaining the string's capacity across frames.
    let illegal = &mut keep.illegal;
    illegal.clone_from(&tree.lock().illegal);
    // `ScaleformManager::Update` 0x00516760: the keys go to the movie in front under the pointer as it stood at the
    // last update, then the moves (`SendMouseMoves` 0x00515680), then the movies are stepped.
    let keys_to = keep.pointer.front();
    let infos = &mut keep.infos;
    infos.clear();
    infos.extend(movies.0.iter().map(|m| MovieInfo {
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
    let mut under: Vec<usize> = Vec::new();
    if cursor.is_some() {
        let with_view = &mut keep.with_view;
        with_view.clear();
        {
            let t = tree.lock();
            with_view.extend(
                movies
                    .0
                    .iter()
                    .map(|m| !m.hid && t.screen_open(&m.name) && m.gui.as_ref().is_some_and(Gui::is_ready)),
            );
        }
        // The view's HitTest (CALL at 0x00515621): the bridge's `daoHit` is the visible-shapes kind.
        paragon_core::gui::system::movies_under_point(at, with_view, &mut under, |i, (x, y), _kind| {
            movies.0[i].gui.as_mut().is_some_and(|g| g.hit_test(x, y))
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
                .0
                .iter()
                .enumerate()
                .filter(|(_, m)| m.name == "tooltips")
                .map(|(i, _)| i),
        );
    }
    let drag_sync = &mut keep.drag_sync;
    drag_sync.clear();
    for &movie in dragging.iter() {
        if !keep.pointer.drag.contains(&movie) {
            drag_sync.extend(keep.pointer.start_dragging(movie, buttons)); // 0x0060F5A3
        }
    }
    std::mem::swap(&mut keep.pointer.drag, dragging);
    let moves = keep.pointer.send_mouse_moves(at, under, infos, buttons); // 0x0051679A
    for (i, m) in movies.0.iter_mut().enumerate() {
        m.over = keep.pointer.hits().contains(&i);
    }
    // The movies each press and release of the frame goes to (`DispatchMouseDown` 0x00512340, `DispatchMouseUp`
    // 0x00512480); a press also makes the front the capture, which the next event then sees.
    let outside = cursor.is_none();
    let event_targets = &mut keep.event_targets;
    event_targets.clear();
    event_targets.extend(button_events.iter().map(|&(_, down)| {
        if down {
            keep.pointer.mouse_down_targets(outside) // 0x00512964
        } else {
            keep.pointer.mouse_up_targets(outside) // 0x00512972
        }
    }));
    // The full-screen scenes closed since the last frame (`CloseScene` 0x00606650 → `GUISystem::CloseScreen`
    // 0x00523FF0): each movie is told below; a scene whose movie is not played has nothing to tell.
    let closed = tree.lock().full_screens.take_closed();
    // The external drag's begin and end (`StartDraggingMessage` 0x0060F3D0, `StopDraggingMessage` 0x0060F5E0) are
    // settled with the movie in front now: the last movie the pointer is over.
    {
        let mut t = tree.lock();
        if t.drag.beginning || t.drag.ending {
            let front = movies
                .0
                .iter()
                .rfind(|m| m.gui.is_some() && m.over)
                .map(|m| m.name.clone());
            t.drag.settle(front);
        }
    }
    // The loading task is the loading screen up, from the load's start until its outro begins.
    let loading_task = {
        let t = tree.lock();
        t.loading_up && !t.loading_outro
    };
    let resized = &mut keep.resized;
    resized.clear();
    // From here to the end of the movies' step the world is theirs to answer with.
    let lending = Lending::new(&lend, world, &mut keep.spare);
    let stepped = 'step: {
        for (i, movie) in movies.0.iter_mut().enumerate() {
            // A scene closed is told so first, as `GUISystem::CloseScreen` tells it (`StopMovie` 0x00511940 →
            // 0x00518CD0, `_root.FinishSceneFromGame`): the movie's `SceneManager.EndMovie` runs its scene's
            // `FinishScene_<label>`, where it pops its input contexts, then its class's `FinishScene` (a level-up sends
            // its end there, the world map `WorldMapClosed`). A scene shown again since (the skills' movie as the
            // spells' scene comes up over it, a screen shown alone again) finds its record finished and starts it again
            // (`GuiMovie::Rewind` 0x00518E00: a record not shown has `StartSceneFromGame` called); one that stays
            // closed is dropped below.
            if closed.iter().any(|screen| screen.movie() == movie.name) && movie.started && !movie.finished {
                stop_movie(movie, at);
                if tree.lock().screen_open(&movie.name) {
                    movie.started = false;
                    movie.finished = false;
                }
            }
            // Which movies are drawn is `IGraphicsInternal::DisplayMovies` (0x00528640): nothing while the screenshot's
            // hide-the-interface flag (+0x154, set only by `RequestScreenshot` 0x00527F90) or `s_suppressMovies`
            // (0x00C31646, never written) is set, and a movie only with its view's slot 0x24 true and slot 0xBC(1) true
            // or the entry's flag set. Covered here: each movie's shown-or-hidden state (`open` and `hid` below, the
            // engine's HideMovie/CloseScreen) and the HUD hide key (`interface_hidden`). No counterpart: the
            // screenshot's hide flag (Paragon's screenshot keeps the interface, render/screenshot.rs), and the
            // reference set and slots 0x24/0xBC, which are Scaleform view state that a Ruffle player has no separate
            // copy of. A scene the engine hides is frozen, not closed (`GUISystem::HideScreen` 0x00523CB0, `HideMovie`
            // 0x00511990): the pointer moved off it to (-999, -999) so every rollover lets go (0x00518860, 0x005188FD),
            // one zero-time frame for the roll-outs to land, then it is neither drawn nor stepped, its contexts staying
            // pushed, and not started again when shown. A screen the engine closes is gone (`CloseScreen` 0x00523FF0):
            // its movie told `_root.FinishSceneFromGame` if nothing has told it yet, then its player dropped, and made
            // again when it is opened.
            let open = tree.lock().screen_open(&movie.name);
            // `CloseHud` closed the HUD's seven: their movies are dropped, made again when the HUD is shown.
            let hud_closed = is_hud_movie(&movie.name) && hud_was_closed;
            if !open && !hud_closed && hidden_not_closed(&movie.name) && movie.gui.is_some() {
                if !movie.hid {
                    movie.held = [false; 3];
                    for call in pointer::hide_movie(movie.gui.is_some()) {
                        match (call, movie.gui.as_mut()) {
                            (HideCall::Move(to), Some(gui)) => gui.mouse_move(f64::from(to.0), f64::from(to.1)),
                            // The player's step is in milliseconds.
                            (HideCall::Step(seconds), Some(gui)) => {
                                gui.tick(std::time::Duration::from_secs_f32(seconds).as_millis() as f64);
                            }
                            (HideCall::Inactive, _) => movie.hid = true,
                            (HideCall::Move(_) | HideCall::Step(_), None) => {}
                        }
                    }
                }
                // A hidden movie is still given its tokens (`DeliverTokens` 0x00519B00 has no test of the record's
                // active byte, and the observers' tick is the whole game's): its callbacks run while it is frozen.
                if pointer::runs_in_load(loading_task, pointer::scene_flags(&movie.name))
                    && let Some(gui) = movie.gui.as_mut()
                {
                    gui.pump_tokens(delta, &mut |path| tree.lock().walk(path));
                }
                shared.0.frames.lock().unwrap()[i] = None;
                continue;
            }
            movie.hid = false;
            if !open {
                if movie.gui.is_some() || movie.started {
                    // `CloseScreen` 0x00523FF0: the movie stopped, then removed. The movie here is a scene's, made by
                    // the manager, so both are there; every definition is kept, as a cached scene's is (`CONVERTED`).
                    for call in pointer::close_screen(true, true, || true) {
                        match call {
                            // A movie the closing above has told is not told again.
                            pointer::CloseCall::Stop => {
                                if movie.started && !movie.finished {
                                    stop_movie(movie, at);
                                }
                            }
                            pointer::CloseCall::Remove { .. } => {
                                movie.gui = None;
                                // The manager's lists let the destroyed movie go (`RemoveUnshownMovies` 0x00515320).
                                keep.pointer.forget(i);
                            }
                        }
                    }
                    movie.finished = false;
                    movie.started = false;
                    movie.elapsed = 0.0;
                    // The new movie has been sent no press: a press of the old one, timed on the old clock, is no first
                    // half of a double click on the new one, and it holds no button.
                    movie.last_press = [None; 3];
                    movie.double = [false; 3];
                    movie.held = [false; 3];
                    movie.art_hidden = false;
                    movie.picture_bound = false;
                    movie.drawn = false;
                    movie.outro_played = false;
                    shared.0.frames.lock().unwrap()[i] = None;
                }
                continue;
            }
            let failed = movie.gui.is_none() && movie.started;
            let asked = create_movie_view(movie.gui.is_some(), failed, device.is_some());
            if asked == MovieView::NoManager {
                break 'step false;
            }
            if asked == MovieView::Made {
                let Some(device) = device.clone() else {
                    break 'step false;
                };
                let create = movie_view::CreateView {
                    lend: &lend,
                    tree: &tree,
                    shared: &shared,
                    sounds: &sounds,
                    view,
                };
                if !create.make(movie, i, device) {
                    continue;
                }
            }
            let Some(gui) = movie.gui.as_mut() else { continue };
            movie.elapsed += dt;
            // The manager's moves for this movie (`SendMouseMoves`), before it is stepped as the update does
            // (0x00516760).
            if gui.is_ready() {
                for call in drag_sync.iter().chain(&moves) {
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
                // 0x0051AE26).
                let scaled = paragon_core::gui::system::movie_record_step_dt(dt, *movie.time_scale.lock().unwrap());
                gui.tick(f64::from(scaled) * f64::from(paragon_core::ai::ai_slice::MS_PER_SECOND));
                // The steps its `AdvanceFrame`s asked for (the view's `Advance`, 0x0051CD11), each by its own time.
                std::mem::swap(&mut keep.advances, &mut *movie.advances.lock().unwrap());
                for dt in keep.advances.drain(..) {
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
                    && let Some(device) = device.as_ref()
                    && let Some(texture) = lend
                        .with(|lent| {
                            lent.world
                                .ecs()
                                .get_resource::<crate::ui::paperdoll::FigureTarget>()
                                .map(|target| target.texture(&device.device))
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
            // The window changed: the view is the new size and the movie is laid out again, as the engine does.
            if movie.size != view || viewport_changed {
                gui.resize(view);
                movie.size = view;
                resized.push((movie.image.id(), view));
                gui.invoke("MovieUtils", "UpdateAllLayouts", &[]);
            }
            if !movie.started {
                movie.started = true;
                // PARAGON_GUI_TRACE_MOUSE: each mouse event the movie is sent, and what it lands on, in the log.
                if std::env::var_os("PARAGON_GUI_TRACE_MOUSE").is_some() {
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
                gui.invoke("MovieUtils", "UpdateAllLayouts", &[]);
            }
            // The loading screen's end: the engine plays the movie's Outro (`_root.PlayScene("Outro")`, 0x005119F0) and
            // closes the scene when the movie names it in `_root.WaitingToBeStopped` (0x0051AE72). Loading alone:
            // LightLoading's `b` has no outro bit, so its close drops it at once (`GUIScene::Close` 0x00A55910, the
            // load screen's `run`).
            if movie.name == "load_town" {
                let outro = tree.lock().loading_outro;
                if outro && !movie.outro_played {
                    play_outro_now(gui, &movie.name, &mut movie.outro_played);
                } else if movie.outro_played
                    && matches!(gui.get_variable("_root.WaitingToBeStopped"), ExternalValue::String(s) if !s.is_empty())
                {
                    tree.lock().loading_closed = true;
                }
            }
            // The Saving scene's end likewise: its hide plays the Outro (its scene flags' bit 4, 0x00A55910), and the
            // movie's frame 31 names the scene to close (saving.rs).
            if movie.name == "savescreen" {
                let outro = tree.lock().saving_outro;
                if outro && !movie.outro_played {
                    play_outro_now(gui, &movie.name, &mut movie.outro_played);
                } else if movie.outro_played
                    && matches!(gui.get_variable("_root.WaitingToBeStopped"), ExternalValue::String(s) if !s.is_empty())
                {
                    tree.lock().saving_closed = true;
                }
            }
            if !movie.art_hidden
                && movie.elapsed > 0.5
                && let Some((_, clip)) = PAPERDOLL_ART.iter().find(|(m, _)| *m == movie.name)
            {
                movie.art_hidden = true;
                gui.set_variable(&format!("{clip}._visible"), ExternalValue::Bool(false));
            }
            // The data the movie observes, delivered as the engine delivers it.
            tree.lock().resolution = size;
            // (The tree is locked per lookup: the callbacks the batch runs ask the hook for more.)
            if runs {
                gui.pump_tokens(delta, &mut |path| tree.lock().walk(path));
            }
            updates::deliver(&movie.name, movie.started, gui, &tree, &mut keep.map_batch);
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
                for (&(id, down), targets) in button_events.iter().zip(event_targets.iter()) {
                    let slot = usize::from(id);
                    // The front, the drag list's other movies (0x0051243C, 0x00512573, 0x0051258A) and the capture
                    // other than the front (0x0051245F, 0x005125AB); a release outside the viewport goes to none
                    // (0x005124E4).
                    if !targets.contains(&i) {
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
            for call in drag_sync.iter().chain(&moves) {
                if let Call::Sync { movie: m, down } = call
                    && *m == i
                {
                    let mask = pointer::held_mask(movie.held, movie.double);
                    let (x, y) = cursor.unwrap_or((0.0, 0.0));
                    for call in pointer::sync_buttons(mask, *down) {
                        match call {
                            ButtonCall::Down(id) => {
                                if id == 0 {
                                    gui.mouse_button(x, y, 0, true);
                                }
                                gui.mouse_event("onMouseDown", id);
                                movie.held[usize::from(id)] = true;
                            }
                            ButtonCall::Up(id) => button_up(gui, &mut movie.held, &mut movie.double, id, x, y),
                        }
                    }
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
            // The movie's picture is kept while it is unchanged: Ruffle walks and draws the whole stage at each call,
            // and nine movies of the HUD did that every frame (5 ms of a 13 ms update). A movie with a picture of the
            // engine's own (the paperdoll's figure, drawn by the world) changes without the movie knowing.
            //
            // Over the frame (the vanilla path's layers, paragon-gui layers.rs) a movie that blends with nothing under
            // it keeps its picture in a texture of its own, laid over the scene each frame, and is drawn again only
            // when it changes. One whose blend modes act on the scene (the death screen's) is replayed over it, so
            // drawn each frame: a command buffer can be submitted once, and a movie not drawn would be missing from
            // that frame (the conversation's bars and text alternated with the bare scene, #400).
            let outside = PAPERDOLL_ART.iter().any(|(m, _)| *m == movie.name);
            let over = shared.0.layers.is_on();
            if !movie.drawn || outside || movie.drawn_over != over || gui.needs_render() || (over && gui.replays()) {
                let _span = bevy::log::info_span!("gui render").entered();
                gui.render();
                movie.drawn = true;
                movie.drawn_over = over;
            }
            if over {
                gui.show_kept();
            }
            // Drawn over the frame, the movie has no picture of its own.
            let own = gui.texture().filter(|_| !shared.0.layers.is_on());
            shared.0.frames.lock().unwrap()[i] = own.map(|texture| (texture, movie.image.id()));
        }
        true
    };
    drop(lending);
    ime_messages.clear();
    *world.resource_mut::<GuiTaken>() = taken;
    if !resized.is_empty() {
        let mut images = world.resource_mut::<Assets<Image>>();
        for (image, view) in resized.drain(..) {
            if let Some(mut image) = images.get_mut(image) {
                *image = blank_image(view);
            }
        }
    }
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
