//! The movies' drive each frame: the window's input given to them, their frames stepped, their calls served.

use crate::conversation::dialogue::talks::Talks;
use crate::ui::gui::hook::Hook;
use crate::ui::gui::lend::{Lend, Lending};
use crate::ui::gui::movies::{
    GUI_MOVIE_CURSOR, HUD, MovieView, Movies, PAPERDOLL_ART, atlases, blank_image, button_up, converted,
    create_movie_view, gui_movie, play_outro_now, stop_movie,
};
use crate::ui::gui::remote_hooks::{GuiInput, RemoteEvent};
use crate::ui::gui::screen_messages::TalkAsked;
use crate::ui::gui::{GuiCalls, Messages, Shared, SharedTree};
use crate::ui::hud::GuiTaken;
use crate::world::level::Install;
use bevy::ecs::message::{MessageCursor, Messages as BevyMessages};
use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use paragon_core::gui::screens::{hidden_not_closed, is_hud_movie};
use paragon_core::gui::system::unescape;
use paragon_core::gui::tree::Invoke;
use paragon_gui::ime::{Message, ResultString};
use paragon_gui::keys::RawKey;
use paragon_gui::player::{ExternalValue, Gui};
use paragon_gui::pointer::{ButtonCall, Call, HideCall, MovieInfo, Pointer, Viewport, ViewportCache};
use paragon_gui::{gfx, keys, pointer};
use std::cell::RefCell;
use std::sync::{Arc, Mutex};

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
    let mut notches: f32 = raw
        .wheel
        .read(world.resource())
        .map(|e| {
            if e.unit == MouseScrollUnit::Line {
                e.y
            } else {
                e.y / 40.0
            }
        })
        .sum();
    let button_events = &mut keep.button_events;
    button_events.clear();
    let typed = &mut keep.typed;
    typed.clear();
    let mouse = world.resource::<ButtonInput<MouseButton>>();
    let mouse_buttons = [MouseButton::Left, MouseButton::Right, MouseButton::Middle];
    let pointer_buttons = mouse_buttons.map(|button| mouse.pressed(button));
    for (id, button) in (0u8..).zip(mouse_buttons) {
        let pressed = mouse.just_pressed(button);
        let released = mouse.just_released(button);
        if pressed {
            button_events.push((id, true));
        }
        if released {
            button_events.push((id, false));
        }
    }
    let remote_down = {
        let GuiInput { events, down, .. } = world.resource_mut::<GuiInput>().into_inner();
        for event in events.drain(..) {
            match event {
                RemoteEvent::Button(id, pressed) => {
                    button_events.push((id, pressed));
                    if let Some(state) = down.get_mut(usize::from(id)) {
                        *state = pressed;
                    }
                }
                RemoteEvent::Wheel(n) => notches += n,
                RemoteEvent::Text(t) => typed.extend(t.chars()),
            }
        }
        *down
    };
    // The raw input `SendKeysAndText` 0x00514C90 reads: the typed characters (the keys' text, an input method's
    // commits, a test's typing) and the key records, the modifiers being what is held as each key goes.
    let keyboard = world.resource::<ButtonInput<KeyCode>>();
    let held = |a: KeyCode, b: KeyCode| keyboard.pressed(a) || keyboard.pressed(b);
    let shift = held(KeyCode::ShiftLeft, KeyCode::ShiftRight);
    let modifiers = keys::modifier_flags(
        shift,
        held(KeyCode::ControlLeft, KeyCode::ControlRight),
        held(KeyCode::AltLeft, KeyCode::AltRight),
    );
    let records = &mut keep.records;
    records.clear();
    for k in raw.keys.read(world.resource()) {
        if let Some(code) = vk_of(k.key_code) {
            records.push(RawKey {
                code,
                state: if k.state.is_pressed() { keys::KEY_DOWN } else { 0 },
                flags: modifiers,
            });
        }
        if k.state.is_pressed()
            && let Some(text) = &k.text
        {
            typed.extend(text.chars());
        }
    }
    // The window's focus, as `HandleEvent` 0x009503F0 is told it: SetFocus (type 8) and KillFocus (type 9), to every
    // movie.
    let focus_events = &mut keep.focus_events;
    focus_events.clear();
    focus_events.extend(raw.focus.read(world.resource()).map(|f| f.focused));
    // An input method's events. Under the Korean layout they are the exe's IME messages (type 14, `FUN_009D64C0`: a
    // composition shows in the text field and a result string is inserted); under another the exe leaves them
    // (answers 0) and a result is typed text.
    let layout = keyboard_layout();
    let korean = layout == paragon_gui::ime::KOREAN;
    let ime_messages = &mut keep.ime_messages;
    ime_messages.clear();
    for event in raw.ime.read(world.resource()) {
        use paragon_gui::ime;
        let message = |message, wparam, lparam| Message {
            kind: 0,
            message,
            wparam,
            lparam,
        };
        match event {
            bevy::window::Ime::Enabled { .. } if korean => {
                ime_messages.push((
                    message(ime::WM_IME_STARTCOMPOSITION, 0, 0),
                    ResultString::Text(String::new()),
                ));
            }
            bevy::window::Ime::Preedit { value, .. } if korean => {
                if let Some(unit) = value.encode_utf16().next() {
                    let lparam = ime::CS_INSERTCHAR | ime::CS_NOMOVECARET;
                    ime_messages.push((
                        message(ime::WM_IME_COMPOSITION, u32::from(unit), lparam),
                        ResultString::Text(String::new()),
                    ));
                }
            }
            bevy::window::Ime::Commit { value, .. } if korean => {
                ime_messages.push((
                    message(ime::WM_IME_COMPOSITION, 0, ime::GCS_RESULTSTR),
                    ResultString::Text(value.clone()),
                ));
            }
            bevy::window::Ime::Disabled { .. } if korean => {
                ime_messages.push((
                    message(ime::WM_IME_ENDCOMPOSITION, 0, 0),
                    ResultString::Text(String::new()),
                ));
            }
            bevy::window::Ime::Commit { value, .. } => typed.extend(value.chars()),
            _ => {}
        }
    }
    // A press begins: whether the interface takes it is told below, by the movie it is over.
    let mut taken = {
        let mut taken = world.resource_mut::<GuiTaken>();
        for &(id, down) in button_events.iter() {
            if down && let Some(took) = taken.1.get_mut(usize::from(id)) {
                *took = false;
            }
        }
        GuiTaken(taken.0, taken.1)
    };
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
                let (index, registered, talks, calls, messages, contexts) = lend
                    .with(|lent| {
                        let ecs = lent.world.ecs();
                        (
                            ecs.resource::<Install>().0.clone(),
                            ecs.resource::<crate::ui::portrait::Registered>().0.clone(),
                            ecs.resource::<Talks>().clone(),
                            ecs.resource::<GuiCalls>().0.clone(),
                            ecs.resource::<Messages>().0.clone(),
                            ecs.resource::<crate::input::contexts::ContextCommands>().clone(),
                        )
                    })
                    .expect("movie creation runs with the world lent");
                let file = format!("{}.gfx", movie.name.trim_end_matches(".gfx"));
                let mut movie_size = view;
                // A new movie's scale is real speed (`GuiMovie::GuiMovie` 0x0051A040).
                let time_scale = Arc::new(Mutex::new(paragon_core::gui::system::GUI_MOVIE_TIME_SCALE));
                let advances: Arc<Mutex<Vec<f32>>> = Arc::default();
                let result = (|| {
                    let swf = converted(&index, &file)?;
                    // What a movie loads: other movies (the fonts), and pictures by `img://`.
                    let pictures = RefCell::new(atlases(&index).fresh().with_registered(registered));
                    let install = index.clone();
                    let files = Box::new(move |url: &str| {
                        let rest = url.strip_prefix("img://").or_else(|| url.strip_prefix("imgps://"));
                        if let Some(name) = rest {
                            debug!("gui: img://{name}");
                            // A file's picture (`FILE:<path>`, the bridge having escaped it into a path).
                            let named;
                            let name = match name.strip_prefix("file/") {
                                Some(escaped) => {
                                    named = format!("FILE:{}", unescape(escaped));
                                    named.as_str()
                                }
                                None => name,
                            };
                            return pictures
                                .borrow_mut()
                                .picture(name.trim_end_matches('/'))
                                .map(|p| p.png());
                        }
                        let file = url.rsplit('/').next().unwrap_or("");
                        // A movie loaded into a movie (the fonts'): its pictures resolved too.
                        converted(&install, &file.replace(".swf", ".gfx"))
                            .ok()
                            .map(|s| s.as_ref().clone())
                    });
                    let hook = Hook {
                        time_scale: time_scale.clone(),
                        advanced: 0,
                        advances: advances.clone(),
                        install: index.clone(),
                        talks,
                        tree: tree.clone(),
                        calls,
                        messages,
                        sounds: sounds.clone(),
                        contexts,
                        movie: movie.name.clone(),
                        tags: crate::conversation::dialogue::talks::dialog_tags(&index),
                        lend: lend.clone(),
                    };
                    // As the engine makes a view (lib-agent-2): the view is the window's, NoScale, centred; the movie
                    // is told its authored size (`_root.OriginalStageWidth`, from its header); the layouts are made
                    // against the window.
                    let own = gfx::stage_size(&swf).unwrap_or((1024, 768));
                    movie_size = own;
                    // `gui_movie` (0x0051A040) gives it its own name too (the engine's record name, which a message
                    // box's callbacks name the movie by) and starts its cursor again.
                    let init = gui_movie(&mut tree.lock(), &movie.name, own);
                    let _device_phase = paragon_assets::profile::phase("gui Gui::on_device");
                    let mut gui = Gui::on_device(
                        device,
                        &swf,
                        &file.replace(".gfx", ".swf"),
                        view,
                        files,
                        Some(Box::new(hook)),
                        &init,
                        (shared.0.layers.clone(), i),
                    )?;
                    // The game's two fonts, as its GFxFontMap names them.
                    if let (Ok(text), Ok(title)) = (index.read("nogard_text.ttf"), index.read("nogard.ttf")) {
                        gui.register_font(&["$BodyFont", "Dragon Text"], &text);
                        gui.register_font(&["$TitleFont", "Nogard"], &title);
                    }
                    Ok::<_, String>(gui)
                })();
                match result {
                    Ok(gui) => {
                        movie.gui = Some(gui);
                        movie.time_scale = time_scale;
                        movie.advances = advances;
                        movie.size = view;
                        movie.own = movie_size;
                    }
                    Err(e) => {
                        error!("gui {}: {e}", movie.name);
                        movie.started = true;
                        if movie.name == "worldmap" {
                            tree.lock().map_movie = false;
                        }
                        continue;
                    }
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
                let advances = std::mem::take(&mut *movie.advances.lock().unwrap());
                for dt in advances {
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
            // A travel's leg: the engine's load step 7 asks the world map's movie whether it is still travelling and
            // animating its route (GUIWorldMap 0x0072EDC0, WorldMap.as's `GetTravelling` and `GetAnimating`);
            // gui_map.rs's `travel` holds the load.
            if movie.name == "worldmap" && tree.lock().map_leg != paragon_core::gui::panels::world_map::Leg::None {
                let travelling = matches!(gui.invoke("WorldMap", "GetTravelling", &[]), ExternalValue::Bool(true));
                let animating = matches!(gui.invoke("WorldMap", "GetAnimating", &[]), ExternalValue::Bool(true));
                tree.lock().map_motion = Some((travelling, animating));
            }
            // The conversation movie is told when a line's voice ends (`Conversation.OnNPCLineFinished`, the engine's
            // call from the dialogue mode): with subtitles at 0 it shows a voiced line's text, if replies are to come,
            // 5 s after.
            if movie.name == paragon_core::gui::views::CONVERSATION_MOVIE {
                let over = tree.lock().conversation.as_ref().is_some_and(|c| c.voice_over);
                // Each frame the voice is finished, as the exe calls it (0x0068DDD0 -> 0x0068CC60); the movie's own
                // `m_bDoCallback` lets the first call do its work (Conversation.as's OnNPCLineFinished).
                if over
                    && let Some(call) =
                        paragon_core::gui::views::invoke_conversation_on_npc_line_finished(&[movie.name.as_str()])
                {
                    gui.invoke(&call.object, &call.method, &[]);
                }
            }
            // The floaty layer's lists, given once a frame as the engine's update gives them (0x0063E5B0, floaty.rs),
            // kept while the movie cannot take them.
            if movie.name == "floatylayer" {
                let batch = {
                    let mut t = tree.lock();
                    t.floaty_ready = true;
                    std::mem::take(&mut t.floaty)
                };
                crate::ui::floaty::deliver(batch, gui);
            }
            // The area map's batch of creatures, as the engine pushes it (`SharedMap.Batch*`), then the movie's update.
            //
            // map.rs builds each scene's batch when `UpdateSharedMapCreatures` (0x00610D50) would: the minimap's at
            // most 15 times a second, the full map's when it is shown. Each is sent once its movie has started (the
            // exe's gate: the scene's movie found, `ScaleformManager::FindMovie`).
            let (pending, fogged) = if matches!(movie.name.as_str(), "minimap" | "map") && movie.started {
                let t = tree.lock();
                let (built, sent) = if movie.name == "minimap" {
                    (&t.mapview.minimap_batch, &mut keep.map_batch.0)
                } else {
                    (&t.mapview.map_batch, &mut keep.map_batch.1)
                };
                let pending = (built.serial != *sent).then(|| {
                    *sent = built.serial;
                    let list = ExternalValue::List;
                    (
                        list(built.ids.iter().map(|&i| ExternalValue::Number(f64::from(i))).collect()),
                        list(
                            built
                                .positions
                                .iter()
                                .map(|&f| ExternalValue::Number(f64::from(f)))
                                .collect(),
                        ),
                        list(
                            built
                                .flags
                                .iter()
                                .map(|&i| ExternalValue::Number(f64::from(i)))
                                .collect(),
                        ),
                    )
                });
                (pending, movie.name == "map" && t.mapview.fogged)
            } else {
                (None, false)
            };
            // The area map's fog: the clip for `mapmask` holds the picture through the explored ground (gui_map.rs,
            // fog.rs), shown as it is, in the place of the three layers' `alpha` and `erase` blends, which Ruffle does
            // not make of them what the game's Scaleform does: that clip is drawn normally and the two copies of the
            // picture are hidden. The host's own, set each frame the map's movie is up (no part of the batch).
            if fogged {
                gui.set_variable(
                    "Map.cm_MapContainer.Map_mc.MapMask_mc.blendMode",
                    ExternalValue::String("normal".into()),
                );
                for path in [
                    "Map.cm_MapContainer.Map_mc.MapImage_mc._visible",
                    "Map.cm_MapContainer.Map_mc.MapImageAlpha_mc._visible",
                ] {
                    gui.set_variable(path, ExternalValue::Bool(false));
                }
            }
            if let Some((ids, positions, flags)) = pending {
                gui.set_variable("SharedLibrary.SharedMap.BatchCreatureIDs", ids);
                gui.set_variable("SharedLibrary.SharedMap.BatchCreaturePositionsOrientations", positions);
                gui.set_variable("SharedLibrary.SharedMap.BatchCreatureFlags", flags);
                if movie.name == "minimap" {
                    gui.invoke("MiniMap.Instance", "UpdateMinimap", &[]);
                } else {
                    gui.invoke("Map", "UpdateAreaMap", &[]);
                }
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
            // The external drag's calls into the movies: Tooltips follows the pointer (`Tooltips.StartDragging(x, y)`
            // after a move to it, 0x0060F3D0), and the movie the drag began in is told it is over (0x0060F5E0).
            {
                let mut t = tree.lock();
                let start = movie.name == "tooltips" && std::mem::take(&mut t.drag.tell_tooltips);
                let stop = t.drag.end.as_deref() == Some(movie.name.as_str());
                let end_value = t.drag.end_value;
                let drag_at = t.drag.at;
                if stop {
                    t.drag.end = None;
                }
                drop(t);
                if start {
                    // The handler's calls on Tooltips, in its order (0x0060F4F6-0x0060F56E), at the pointer.
                    use paragon_core::gui::views::StartDraggingCall;
                    let (x, y) = cursor.unwrap_or((0.0, 0.0));
                    for call in paragon_core::gui::views::handle_message_start_dragging_message(drag_at) {
                        match call {
                            StartDraggingCall::Press(button) => {
                                // As a press is given a movie below: Ruffle's hit areas, then the movies' listeners.
                                let _ = gui.mouse_button(x, y, button, true);
                                gui.mouse_event("onMouseDown", button);
                            }
                            StartDraggingCall::Move => gui.mouse_move(x, y),
                            StartDraggingCall::Step(dt) => gui.tick(f64::from(dt)),
                            StartDraggingCall::Invoke([a, b]) => {
                                gui.invoke(
                                    "Tooltips",
                                    "StartDragging",
                                    &[ExternalValue::Number(a), ExternalValue::Number(b)],
                                );
                            }
                        }
                    }
                }
                if stop {
                    // With the message's bool, its one argument (0x0060F648-0x0060F669).
                    gui.invoke(
                        "Behaviour.DragAndDropable",
                        "StopExternalDrag",
                        &[ExternalValue::Bool(end_value)],
                    );
                }
            }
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
    if !stepped {
        return;
    }
    // For the cursor's pick (controls.rs `update_cursor`): MouseOverInterface (0x00511420) and GUITargetedPlayer.
    let mut pointer_over = world.resource_mut::<crate::ui::hud::PointerOverGui>();
    pointer_over.over = keep.pointer.over_interface(true);
    // The default cursor (`ScaleformManager::Update` 0x00516760): the capture movie's, else the topmost one under the
    // pointer's.
    {
        let mut t = tree.lock();
        // `GUI.Dragging` (StartDraggingMessage 0x0060F3D0 sets it, StopDragging clears it).
        pointer_over.asked.append(&mut t.cursor_asks);
        let of = |at: Option<usize>| {
            let movie = movies.0.get(at?).filter(|m| m.gui.is_some())?;
            Some(t.cursors.get(&movie.name).map_or(GUI_MOVIE_CURSOR, String::as_str))
        };
        let capture = of(keep.pointer.capture);
        // As `interface_default`: retain the previous cursor when over the interface with no live movie.
        let asked = if pointer_over.over || capture.is_some() {
            capture.or_else(|| of(keep.pointer.front()))
        } else {
            Some(paragon_core::input::cursor::STANDARD)
        };
        if let Some(asked) = asked {
            let name = if t.drag.active {
                paragon_core::input::cursor::DRAG_CURSOR
            } else {
                asked
            };
            pointer_over.cursor.clear();
            pointer_over.cursor.push_str(name);
        }
    }
    pointer_over.targeted_player = tree
        .lock()
        .written
        .get("GameModeExplore.GUITargetedPlayer")
        .and_then(|v| v.trim().parse::<i64>().ok())
        .and_then(paragon_core::gui::system::targeted_player);
    if talk_asked.is_some() {
        world.resource_mut::<TalkAsked>().0 = talk_asked;
    }
    if let Some(member) = portrait_clicked
        && world
            .resource::<paragon_core::game::party::PartyData>()
            .membership
            .active()
            .contains(&member)
    {
        // Selecting a party member can synchronously run the member's ON_SELECT script.
        let world = paragon_core::world::World::from_ecs_mut(world);
        let changed = paragon_core::game::party::selection::select(
            &mut paragon_core::scripting::delivery::functions(world).game,
            member,
            shift,
        );
        info!(
            "portrait click: {} {}",
            world.get(member).map_or("?", |o| o.tag.as_str()),
            if changed { "selected" } else { "kept" }
        );
    }
    // `HandleMessage_InvokeCallbackMessage` (0x0060ED40) finds the movie by name and calls it now, hidden or not, and
    // comes to nothing with none loaded: what the loop above has left of the callbacks.
    keep.invokes
        .extend(tree.lock().invokes.extract_if(.., |call| call.argument.is_some()));
    for call in keep.invokes.drain(..) {
        if let Some(gui) = movies
            .0
            .iter_mut()
            .find(|m| m.name == call.movie)
            .and_then(|m| m.gui.as_mut())
        {
            let args = call.argument.map(ExternalValue::String);
            gui.invoke(&call.object, &call.method, args.as_slice());
        } else {
            debug!("gui: no movie {} for {}.{}", call.movie, call.object, call.method);
        }
    }
    // The posted stops the loop above has left (`HandleMessage_StopMovieMessage` 0x00511A50, delivered in the GUI
    // update after the movies' step): each stops the loaded movie of its name, hidden or not, and is dropped with none
    // loaded.
    keep.invokes
        .extend(tree.lock().invokes.extract_if(.., |call| call.is_stop_movie()));
    for stop in keep.invokes.drain(..) {
        if let Some(movie) = movies.0.iter_mut().find(|m| m.gui.is_some() && m.name == stop.movie) {
            stop_movie(movie, at);
        } else {
            debug!("gui: no movie {} to stop", stop.movie);
        }
    }
    scripted(movies);
}

/// Scripted input for pictures and tests: `PARAGON_GUI_CLICK="x,y[,seconds]"` clicks the first movie.
fn scripted(movies: &mut Movies) {
    let Ok(spec) = std::env::var("PARAGON_GUI_CLICK") else {
        return;
    };
    let v: Vec<f64> = spec.split(',').filter_map(|s| s.trim().parse().ok()).collect();
    let [x, y, rest @ ..] = v.as_slice() else { return };
    let at = rest.first().copied().unwrap_or(3.0) as f32;
    let Some(movie) = movies.0.first_mut() else { return };
    let (elapsed, started) = (movie.elapsed, movie.started);
    let Some(gui) = movie.gui.as_mut() else { return };
    if !started {
        return;
    }
    // The frame the time is crossed in: 20 ms either side is the same frame at any rate worth having.
    if (elapsed - at).abs() < 0.02 {
        gui.mouse_move(*x, *y);
        gui.mouse_button(*x, *y, 0, true);
    } else if (elapsed - at - 0.1).abs() < 0.02 {
        gui.mouse_button(*x, *y, 0, false);
    }
}

/// The language of the keyboard layout in use (`GetKeyboardLayout(0)`'s low word, 0x009D655F): 0 where there is none to
/// ask.
fn keyboard_layout() -> u16 {
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn GetKeyboardLayout(thread: u32) -> isize;
        }
        // SAFETY: a plain query of the calling thread's layout; no pointer is passed or kept.
        (unsafe { GetKeyboardLayout(0) } & 0xFFFF) as u16
    }
    #[cfg(not(windows))]
    {
        0
    }
}

/// The engine's key code (the Windows virtual key) of a key, for the raw input's key records.
fn vk_of(key: KeyCode) -> Option<u32> {
    use KeyCode::*;
    const LETTERS: [KeyCode; 26] = [
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO, KeyP, KeyQ, KeyR,
        KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
    ];
    const DIGITS: [KeyCode; 10] = [
        Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
    ];
    const PADS: [KeyCode; 10] = [
        Numpad0, Numpad1, Numpad2, Numpad3, Numpad4, Numpad5, Numpad6, Numpad7, Numpad8, Numpad9,
    ];
    const FUNCTION: [KeyCode; 15] = [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12, F13, F14, F15];
    if let Some(i) = LETTERS.iter().position(|k| *k == key) {
        return Some(0x41 + i as u32);
    }
    if let Some(i) = DIGITS.iter().position(|k| *k == key) {
        return Some(0x30 + i as u32);
    }
    if let Some(i) = PADS.iter().position(|k| *k == key) {
        return Some(0x60 + i as u32);
    }
    if let Some(i) = FUNCTION.iter().position(|k| *k == key) {
        return Some(0x70 + i as u32);
    }
    Some(match key {
        Backspace => 0x08,
        Tab => 0x09,
        Enter | NumpadEnter => 0x0D,
        ShiftLeft | ShiftRight => 0x10,
        ControlLeft | ControlRight => 0x11,
        AltLeft | AltRight => 0x12,
        Pause => 0x13,
        CapsLock => 0x14,
        Escape => 0x1B,
        Space => 0x20,
        PageUp => 0x21,
        PageDown => 0x22,
        End => 0x23,
        Home => 0x24,
        ArrowLeft => 0x25,
        ArrowUp => 0x26,
        ArrowRight => 0x27,
        ArrowDown => 0x28,
        Insert => 0x2D,
        Delete => 0x2E,
        NumpadMultiply => 0x6A,
        NumpadAdd => 0x6B,
        NumpadSubtract => 0x6D,
        NumpadDecimal => 0x6E,
        NumpadDivide => 0x6F,
        NumLock => 0x90,
        ScrollLock => 0x91,
        Semicolon => 0xBA,
        Equal => 0xBB,
        Comma => 0xBC,
        Minus => 0xBD,
        Period => 0xBE,
        Slash => 0xBF,
        Backquote => 0xC0,
        BracketLeft => 0xDB,
        Backslash => 0xDC,
        BracketRight => 0xDD,
        Quote => 0xDE,
        _ => return None,
    })
}
