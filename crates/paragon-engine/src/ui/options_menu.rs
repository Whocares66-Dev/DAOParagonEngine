//! The Options screen (issue #19): the game's own `optionsmenu` movie over the options (options.rs, which says where
//! the values are from and what takes effect).

use crate::audio::mixer::Volumes;
use crate::ui::gui::SharedTree;
use bevy::prelude::*;
use paragon_core::gui::panels::options::{DisplayChange, Options};
use paragon_core::gui::tree::KeyEdit;
use paragon_core::world::state::object_table::Objects;
use paragon_data::tables::Tables;

/// The client options' group of the Controls tab, whose save, read and restore are the key bindings' too
/// (`SaveGroupToIni` 0x005DE5B0, `CopyTabFrom` 0x005E49C0, `RestoreTabDefaults` 0x005E5F40 each test it for 2).
const CONTROLS_GROUP: i32 = 2;
/// The client options' group of the Video tab (`RestoreTabDefaults` group 4).
const VIDEO_GROUP: i32 = 4;

/// Host half of `CClientOptions::HandleMessage_CommitOptionsMessage` (0x005E6B60, `CClientOptions.cpp:968-970`):
/// commits the options via `SaveToDragonAgeIni` and queues `KeyEdit::Save` for `SaveGroupToIni`'s `group == 2`
/// `Input::SaveKeyBindings` (`CClientOptions.cpp:308-309`).
fn commit_options(tree: &mut paragon_core::gui::tree::Tree, options_file: Option<&std::path::Path>) {
    crate::ui::options::commit_message_to(&mut tree.options, options_file);
    tree.key_edits.push(KeyEdit::Save);
}

/// The options' messages, and the Controls tab's remapping ones (core's `RemapMessage`, queued for [`key_remap`]).
/// False where the message is none of them.
pub(crate) fn message_with_options(
    message: &str,
    tree: &SharedTree,
    world: Option<&mut paragon_core::world::World>,
    options_file: Option<&std::path::Path>,
) -> bool {
    {
        let mut t = tree.lock();
        if let Some(remap) = paragon_core::input::bindings::RemapMessage::parse(message) {
            t.remap_messages.push(remap);
            return true;
        }
    }
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    match name {
        "ClientOptions.SetClientOptionMessage" => {
            if let Some((option, value)) = args.split_once(' ') {
                if option == paragon_types::options::KEY_FPS_LIMIT {
                    if let Some(chosen) = crate::frame::fps_limit::FramePacer::parse_choice_token(value) {
                        tree.lock()
                            .mod_options
                            .insert(option.to_owned(), chosen.to_choice().to_string());
                        if let Some(world) = world
                            && let Some(mut pacer) = world
                                .ecs_mut()
                                .get_resource_mut::<crate::frame::fps_limit::FramePacer>()
                        {
                            pacer.set_draft(chosen);
                        }
                    }
                    return true;
                }
                let mut t = tree.lock();
                if t.mod_options.contains_key(option) {
                    use crate::render::enhancements::{KEY_AO, KEY_GI, KEY_PATH_TRACING, KEY_RAY_AO, KEY_RAY_QUALITY};
                    if let Some(ray) = t.mod_options.get(KEY_RAY_AO) {
                        let active = ray == "1";
                        if (option == KEY_AO && active) || (matches!(option, KEY_RAY_QUALITY | KEY_GI) && !active) {
                            return true;
                        }
                        // Queue both changes together so the observer, OK and Cancel see the same pair.
                        let checked = value == "1" || value.eq_ignore_ascii_case("true");
                        if option == KEY_PATH_TRACING && checked && t.mod_options.get(KEY_GI).is_some_and(|v| v == "0")
                        {
                            t.mod_options.insert(KEY_GI.into(), "1".into());
                            t.mod_option_changes.push((KEY_GI.into(), "1".into()));
                        }
                        let linked = match (option, checked) {
                            (KEY_GI, _) if value == "0" => Some((KEY_PATH_TRACING, "0")),
                            (KEY_PATH_TRACING, true) => Some((KEY_RAY_AO, "1")),
                            (KEY_RAY_AO, false) => Some((KEY_PATH_TRACING, "0")),
                            _ => None,
                        };
                        if let Some((key, state)) = linked
                            && t.mod_options.contains_key(key)
                        {
                            t.mod_options.insert(key.into(), state.into());
                            t.mod_option_changes.push((key.into(), state.into()));
                        }
                    }
                    t.mod_options.insert(option.to_owned(), value.to_owned());
                    t.mod_option_changes.push((option.to_owned(), value.to_owned()));
                } else {
                    t.options.set(option, value);
                }
            }
            true
        }
        "ClientOptions.CommitOptions" => {
            let mut t = tree.lock();
            let t = &mut *t;
            commit_options(t, options_file);
            if let Some(world) = world {
                let in_combat = world.game_mode_controller().mode() == paragon_core::gui::GameMode::Combat;
                if let Some(mut registry) = world
                    .ecs_mut()
                    .get_resource_mut::<paragon_plugin::options::ModOptionsRegistry>()
                {
                    // Flush any same-frame queued mod edits/restores before committing so OK never loses them.
                    let snap_back = crate::mods::native_options::apply_pending_mod_options(
                        &mut registry,
                        t.mod_option_changes.drain(..),
                        t.mod_option_restores.drain(..),
                        in_combat,
                    );
                    for (key, value) in snap_back {
                        t.mod_options.insert(key, value);
                    }
                    registry.commit();
                }
                if let Some(mut pacer) = world
                    .ecs_mut()
                    .get_resource_mut::<crate::frame::fps_limit::FramePacer>()
                {
                    if let Some(new_limit) = pacer.commit_draft() {
                        crate::mods::native_options::write_launcher_value(
                            options_file,
                            paragon_types::options::KEY_FPS_LIMIT,
                            new_limit.ini_value().as_deref(),
                        );
                    }
                    t.mod_options.insert(
                        paragon_types::options::KEY_FPS_LIMIT.to_owned(),
                        pacer.limit().to_choice().to_string(),
                    );
                }
            }
            true
        }
        "ClientOptions.RestoreDefaults" => {
            let group = args.trim().parse().unwrap_or(-1);
            let mut t = tree.lock();
            t.options.restore(group);
            if group == 1 {
                t.options
                    .set(crate::mods::gameplay_options::KEY_DISABLE_INTRO_MOVIES, "1");
            }
            if group == VIDEO_GROUP {
                t.mod_options.insert(
                    paragon_types::options::KEY_FPS_LIMIT.to_owned(),
                    paragon_types::options::FpsLimit::Off.to_choice().to_string(),
                );
                if let Some(world) = world
                    && let Some(mut pacer) = world
                        .ecs_mut()
                        .get_resource_mut::<crate::frame::fps_limit::FramePacer>()
                {
                    pacer.set_draft(paragon_types::options::FpsLimit::Off);
                }
            }
            t.mod_option_restores.push(group);
            if group == CONTROLS_GROUP {
                t.key_edits.push(KeyEdit::Reset);
            }
            true
        }
        _ => false,
    }
}

/// The screen's show (`GUIOptions::OnShow` 0x0072EBE0): the live values taken as the backup that a close puts back.
pub(crate) fn show(cx: &mut crate::ui::gui::dispatch::Cx) {
    let fps_token = cx
        .world
        .ecs_mut()
        .get_resource_mut::<crate::frame::fps_limit::FramePacer>()
        .map(|mut pacer| {
            pacer.clear_draft();
            pacer.limit().to_choice().to_string()
        });
    {
        let mut t = cx.tree.lock();
        t.options.backup();
        if let Some(token) = fps_token {
            t.mod_options
                .insert(paragon_types::options::KEY_FPS_LIMIT.to_owned(), token);
        }
        t.key_edits.push(KeyEdit::Begin);
    }
    if let Some(mut registry) = cx
        .world
        .ecs_mut()
        .get_resource_mut::<paragon_plugin::options::ModOptionsRegistry>()
    {
        registry.backup();
    }
}

/// Every close (`Close` 0x0072EC00), however the screen went (its own Cancel and OK, where OK has committed and so
/// changes nothing, a hide, a Tab to another screen, a mode's pop): the backup put back. The values are read each frame
/// (`apply`), so the revert takes effect with the next. (The exe re-applies the controls, audio and video groups at the
/// close; Paragon acts on the volumes and the difficulty only.)
pub(crate) fn close(cx: &mut crate::ui::gui::dispatch::Cx) {
    let mut t = cx.tree.lock();
    let mut changed = t.options.revert();
    // Discard any uncommitted same-frame mod edits/restores before reverting the registry.
    t.mod_option_changes.clear();
    t.mod_option_restores.clear();
    if let Some(mut registry) = cx
        .world
        .ecs_mut()
        .get_resource_mut::<paragon_plugin::options::ModOptionsRegistry>()
    {
        changed += registry.revert();
        for (key, value) in registry.client_option_tokens() {
            t.mod_options.insert(key, value);
        }
    }
    if let Some(mut pacer) = cx
        .world
        .ecs_mut()
        .get_resource_mut::<crate::frame::fps_limit::FramePacer>()
    {
        if pacer.draft().is_some_and(|draft| draft != pacer.limit()) {
            changed += 1;
        }
        pacer.clear_draft();
        t.mod_options.insert(
            paragon_types::options::KEY_FPS_LIMIT.to_owned(),
            pacer.limit().to_choice().to_string(),
        );
    }
    // Vanilla's RevertAll (0x005E5F60) reloads the file. Back up the live bindings on open
    // so Cancel works with missing slots and a failed OK can be retried without losing edits.
    t.key_edits.push(KeyEdit::Close);
    info!("gui: options closed, {changed} changed values put back");
}

/// Live mouse input resources and window cursor-clip state kept in sync by [`apply_options`].
#[derive(bevy::ecs::system::SystemParam)]
struct LiveInputAndWindow<'w, 's> {
    mouse_buttons: Option<ResMut<'w, crate::input::controls::MouseButtons>>,
    mouse_options: Option<ResMut<'w, crate::input::controls::MouseOptions>>,
    platform: Option<ResMut<'w, crate::Platform>>,
    camera: Option<Res<'w, crate::camera::GameCamera>>,
    cursors: Query<'w, 's, &'static mut bevy::window::CursorOptions, With<bevy::window::PrimaryWindow>>,
}

/// What [`apply`] reads and changes of the app.
#[derive(bevy::ecs::system::SystemParam)]
pub struct ApplyFrame<'w, 's> {
    commands: Commands<'w, 's>,
    tree: Res<'w, SharedTree>,
    volumes: ResMut<'w, Volumes>,
    gamma: ResMut<'w, crate::render::display_gamma::GammaOption>,
    definitions: Res<'w, crate::world::level::MaterialDefinitions>,
    settings: Option<Res<'w, crate::settings::Settings>>,
    effects: ResMut<'w, paragon_core::rendering::frame_effects::FrameEffects>,
    shadows: ResMut<'w, crate::render::shadow::Quality>,
    windows: Query<'w, 's, &'static mut Window, With<bevy::window::PrimaryWindow>>,
    monitors: Query<'w, 's, &'static bevy::window::Monitor, With<bevy::window::PrimaryMonitor>>,
    pacer: Option<ResMut<'w, crate::frame::fps_limit::FramePacer>>,
    render_resolution: Option<ResMut<'w, crate::render::render_scale::RenderResolution>>,
    msaa: crate::render::render_path::GameMsaa<'w>,
    cameras: Query<'w, 's, &'static mut Msaa, With<crate::render::render_path::PathCamera>>,
    live: LiveInputAndWindow<'w, 's>,
}

/// What the options tell the rules ([`apply`]): the difficulty, the gore and the loot's
/// shimmer, and the creatures' show distance.
struct OptionsTold {
    difficulty: i32,
    show_gore: bool,
    loot_shimmer: bool,
    creature_show_distance: f32,
}

/// Let the rules queue the notification after the options are applied. The start menu has no module.
fn notify_module(world: &mut World) {
    if world.contains_resource::<Objects>() {
        paragon_core::gui::panels::options::raise_options_changed(paragon_core::world::World::from_ecs_mut(world));
    }
}

/// Applies the app's options and updates the rules' interface and frame effects directly.
/// An OK also queues the module's OPTIONS_CHANGED event for the next world drain.
pub fn apply(
    frame: ApplyFrame,
    mut interface: ResMut<paragon_core::gui::Interface>,
    mut saved_cache: Local<Option<(u64, Options)>>,
) {
    let told = apply_options(frame, &mut saved_cache);
    if interface.game_difficulty != told.difficulty {
        interface.game_difficulty = told.difficulty;
    }
    if interface.show_gore != told.show_gore {
        interface.show_gore = told.show_gore;
    }
    if interface.loot_shimmer != told.loot_shimmer {
        interface.loot_shimmer = told.loot_shimmer;
    }
    if interface.creature_show_distance != told.creature_show_distance {
        interface.creature_show_distance = told.creature_show_distance;
    }
}

/// [`apply`]'s side of the app: the options read, the volumes, the gamma, the display, the shadows, the lights and the
/// materials' detail; what the rules are told is answered.
fn apply_options(frame: ApplyFrame, saved_cache: &mut Option<(u64, Options)>) -> OptionsTold {
    let ApplyFrame {
        mut commands,
        tree,
        mut volumes,
        mut gamma,
        definitions,
        settings,
        mut shadows,
        mut effects,
        mut windows,
        monitors,
        mut pacer,
        mut render_resolution,
        msaa,
        mut cameras,
        mut live,
    } = frame;
    let mut t = tree.lock();
    if !t.options.loaded() {
        t.options = crate::ui::options::load_from(settings.as_ref().and_then(|s| s.options_file.as_deref()));
    }
    let window = t.resolution;
    t.options.set_window(window);
    if let Ok(monitor) = monitors.single()
        && monitor.physical_width > 0
        && monitor.physical_height > 0
    {
        t.options
            .set_display_size((monitor.physical_width, monitor.physical_height));
    }
    if let Some(samples) = msaa.supported_samples() {
        t.options.set_antialias_samples(samples);
    }
    let difficulty = t.options.difficulty();
    let options_changed = t.options.take_options_changed();
    let loot_shimmer = game_toggle(&t.options, "GameOptions.LootShimmer", "LootShimmer");
    let want = Volumes::from_options(&t.options);
    if *volumes != want {
        *volumes = want;
    }
    t.subtitles = t.options.subtitles();
    // The Gamma option, applied to the whole picture (0x00412F1B, render/display_gamma.rs).
    let want = crate::render::display_gamma::GammaOption(paragon_core::app::screenshot::gamma_of_slider(
        t.options.number("VideoOptions.Gamma"),
    ));
    if *gamma != want {
        *gamma = want;
    }
    // Live mouse button swap and camera/edge-panning mouse options (`RawInputWin32` 0x0087FF40,
    // `CameraControllerBase::ReadInput` 0x007EDC60): read live from `g_ClientOptions` and revert on Cancel.
    let swapped = t.options.number("ControlOptions.SwapMouseButtons") != 0.0;
    let (act, select) = if swapped {
        (MouseButton::Left, MouseButton::Right)
    } else {
        (MouseButton::Right, MouseButton::Left)
    };
    if let Some(buttons) = live.mouse_buttons.as_deref_mut()
        && (buttons.act != act || buttons.select != select)
    {
        buttons.act = act;
        buttons.select = select;
    }
    let sensitivity = t.options.number("ControlOptions.MouseSensitivity");
    let invert_x = t.options.number("ControlOptions.InvertXAxis") != 0.0;
    let invert_y = t.options.number("ControlOptions.InvertYAxis") != 0.0;
    let zoom_sensitivity = t.options.number("ControlOptions.MouseZoomSensitivity");
    let edge_panning = t.options.number("GameOptions.ScreenEdgePanning") != 0.0;
    if let Some(mouse) = live.mouse_options.as_deref_mut()
        && (mouse.sensitivity.to_bits() != sensitivity.to_bits()
            || mouse.invert_x != invert_x
            || mouse.invert_y != invert_y
            || mouse.zoom_sensitivity.to_bits() != zoom_sensitivity.to_bits()
            || mouse.edge_panning != edge_panning)
    {
        mouse.sensitivity = sensitivity;
        mouse.invert_x = invert_x;
        mouse.invert_y = invert_y;
        mouse.zoom_sensitivity = zoom_sensitivity;
        mouse.edge_panning = edge_panning;
    }
    // The graphics detail, chosen again where it changed: `CClientOptions::ApplyChangedOptions` (0x005E1370, GOG; the
    // option compared with the saved one, then `SetGraphicsDetailLevel` 0x00458EB0 ->
    // `MaterialManager::RebindMaterials` 0x004F7BF0, which selects every material's technique again by the level).
    // The texture quality (ApplyChangedOptions -> SwitchTextureQuality 0x005FBD50)
    // drops each package's texture folder of the old quality and adds the new one's, then the live textures are
    // reloaded). PARTIAL: the mips dropped (`mip_skip`) follow at once, for every picture decoded from now on; the
    // index's folder sources are built once (core's install::Options::textures), so the new folder's files are read
    // after a restart. The video options below are the ones only an OK applies (`ApplyChangedOptions` from the commit,
    // 0x005E6B90; a value set on the screen applies the audio options only, 0x005DE283): read from the options as last
    // kept, not the live ones.
    let kept_gen = t.options.kept_generation();
    if saved_cache.as_ref().is_none_or(|(g, _)| *g != kept_gen) {
        *saved_cache = Some((kept_gen, t.options.saved()));
    }
    let saved = &saved_cache.as_ref().expect("populated above").1;
    // ShowGore as last kept: `ApplyChangedOptions` gives every creature its gore level again where it changed
    // (`ApplyGoreLevel`), so a control moved and cancelled leaves the creatures as they were.
    let show_gore = game_toggle(saved, "GameOptions.ShowGore", "ShowGore");
    if let Some(quality) = apply_changed_texture_pack(saved) {
        info!("texture quality {quality}: mips follow now, the texture folder at the next start");
    }
    // The display: what an OK or Alt+Enter asked of it (`ApplyChangedOptions` 0x005E1370, core's
    // `Options::changed_display`). The start's mode is the window's own (main.rs `start_device_window`). A change waits
    // for the display to be known (winit lists the displays as it starts).
    if let Ok(mut primary) = windows.single_mut()
        && let Ok(monitor) = monitors.single()
    {
        let fps_refresh_dirty = pacer
            .as_deref_mut()
            .is_some_and(crate::frame::fps_limit::FramePacer::take_refresh_dirty);
        let change = t.options.take_display_change().or_else(|| {
            (fps_refresh_dirty && t.options.vsync() && !saved.display_mode().windowed).then_some(DisplayChange::Reset)
        });
        if let Some(change) = change {
            let samples = msaa.select(saved);
            for mut camera in &mut cameras {
                camera.set_if_neq(samples);
            }
            if let DisplayChange::Mode(mode) = change {
                if let Some(res) = render_resolution.as_deref_mut() {
                    res.set_selected(UVec2::new(mode.width, mode.height));
                }
                // `PlatformWin32::SetPendingDisplayMode` (0x00413D70) & `ApplyPendingDisplayMode` (0x00413CB0):
                // keep `Platform::full_screen` and cursor confinement in sync with runtime display mode changes.
                if let Some(platform) = live.platform.as_deref_mut() {
                    let full_screen = !mode.windowed;
                    platform.0.full_screen = full_screen;
                    let held = live.camera.as_deref().is_some_and(|c| c.cursor_held);
                    let clip = if full_screen {
                        platform.0.clip_cursor_to_window(held)
                    } else {
                        platform.0.unclip_cursor(held)
                    };
                    if let Some(clip) = clip
                        && let Ok(mut cursor) = live.cursors.single_mut()
                    {
                        let grab = match clip {
                            paragon_core::app::platform::CursorClip::Confined => bevy::window::CursorGrabMode::Confined,
                            paragon_core::app::platform::CursorClip::None => bevy::window::CursorGrabMode::None,
                        };
                        if cursor.grab_mode != grab {
                            cursor.grab_mode = grab;
                        }
                    }
                }
            }
            let fps_limit = pacer
                .as_deref()
                .map_or_default(crate::frame::fps_limit::FramePacer::limit);
            apply_display_change(
                &mut commands,
                &mut primary,
                change,
                t.options.vsync(),
                fps_limit,
                monitor,
            );
        }
    }
    // The sun's shadow maps' flag and level, from the changed options (`ApplyChangedOptions` 0x005E1370:
    // `EnableShadows` -> `ShadowMaps::SetEnabled` 0x00451800, then the level -> `SetGraphicsDetailLevel` 0x00458EB0).
    let mut next = *shadows;
    if crate::render::frame::apply_changed_options(effects.bypass_change_detection(), Some(&mut next.0), saved) {
        effects.set_changed();
    }
    if next != *shadows {
        *shadows = next;
    }
    // `g_creatureShowDistance`, written by `SetGraphicsDetailLevel` (0x00459042) for the level it applied (a new world,
    // a load, takes it again).
    let creature_show_distance = paragon_core::world::objects::scene::creature_show_distance(shadows.0.detail());
    definitions.set_detail(effects.detail(), &mut commands);
    if options_changed {
        commands.queue(notify_module);
    }
    OptionsTold {
        difficulty,
        show_gore,
        loot_shimmer,
        creature_show_distance,
    }
}

/// These toggles treat only the literal "0" as off. Nonzero numbers can be checked through the borrowed read.
fn game_toggle(options: &Options, path: &str, key: &str) -> bool {
    options.number(path) != 0.0 || options.get(&["GameOptions", key]).as_deref() != Some("0")
}

/// What the display is asked to do, on the primary window:
///
/// - The device's reset (`ResetDevice` 0x00865B40, where both cases end) takes the vsync from the options each time it
///   runs (`g_useVSync`, PresentationInterval DEFAULT or IMMEDIATE, 0x00865B83: Fifo or AutoNoVsync).
/// - `D3DGraphicsDriver::SetDisplayMode` (0x0086ADF0): delegates to [`crate::apply_window_mode`] — the exact same
///   path startup uses (`start_device_window`) — keeping the requested windowed size (`WindowedSize::Kept`, an
///   intentional improvement over vanilla's `WindowedSize::Nearest` documented in `docs/DIFFERENCES.md`) and
///   re-centering the window via `make_window_position` after winit applies the resize.
fn apply_display_change(
    commands: &mut Commands,
    window: &mut Mut<Window>,
    change: DisplayChange,
    vsync: bool,
    fps_limit: paragon_types::options::FpsLimit,
    monitor: &bevy::window::Monitor,
) {
    let present_mode = if vsync {
        bevy::window::PresentMode::Fifo
    } else {
        bevy::window::PresentMode::AutoNoVsync
    };
    if window.present_mode != present_mode {
        window.present_mode = present_mode;
    }
    match change {
        DisplayChange::Mode(mode) => {
            crate::apply_window_mode(commands, window, mode, fps_limit, monitor);
        }
        DisplayChange::Reset => {
            // If V-Sync changed in exclusive full screen with an FPS limit active, re-select the refresh rate
            // so hardware V-Sync syncs to (or releases from) the FPS limit immediately.
            if fps_limit.fps().is_some()
                && let bevy::window::WindowMode::Fullscreen(_, bevy::window::VideoModeSelection::Specific(v)) =
                    window.mode
            {
                let mode = paragon_core::gui::panels::options::DisplayMode {
                    width: v.physical_size.x,
                    height: v.physical_size.y,
                    windowed: false,
                };
                crate::apply_window_mode(commands, window, mode, fps_limit, monitor);
            }
        }
    }
}

/// Alt+Enter (`Eclipse::PlatformWin32::OnWindowMessage` 0x00414970: WM_SYSKEYUP of VK_RETURN, 0x00414E76, which Windows
/// sends for a key let go while Alt is held): Full Screen turned over and the options committed as OK commits them
/// (core's `Options::toggle_full_screen`, then `CommitOptionsMessage` sent at once, 0x00414ECD).
pub fn alt_enter(
    keys: Res<ButtonInput<KeyCode>>,
    tree: Res<SharedTree>,
    settings: Option<Res<crate::settings::Settings>>,
) {
    if alt_enter_released(&keys) {
        let mut t = tree.lock();
        t.options.toggle_full_screen();
        info!(
            "Alt+Enter: full screen {}",
            t.options.number("VideoOptions.FullScreen") != 0.0
        );
        commit_options(&mut t, settings.as_ref().and_then(|s| s.options_file.as_deref()));
    }
}

/// WM_SYSKEYUP of VK_RETURN (0x00414E76): Enter let go this frame with either Alt held.
fn alt_enter_released(keys: &ButtonInput<KeyCode>) -> bool {
    keys.just_released(KeyCode::Enter) && keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight])
}

/// Part of `CClientOptions::ApplyChangedOptions` (0x005E1370): a changed `VideoOptions.TexturePack` (0x005E1CBC, `JZ`
/// over the call when unchanged) gives `SetTextureQuality` (0x00459060, 0x005E1CCE) the option at +0x4A0 as read,
/// unclamped (`Options::texture_quality`, as the start-up's). The quality set holds the option last applied (nothing
/// else sets it after the start-up), so the option differing from it is the option changed. Answers the quality set
/// where it changed.
pub fn apply_changed_texture_pack(options: &paragon_core::gui::panels::options::Options) -> Option<i32> {
    let quality = options.texture_quality();
    if paragon_assets::texture_quality() == quality {
        return None;
    }
    paragon_assets::set_texture_quality(quality);
    Some(quality)
}

/// The Controls tab's side of the keys (`GroupedInputMappings`, the data tree's `InputMappings`): the movie's remapping
/// messages handed to the input's remap (core's `Remapping::handle`), what the Options screen asked of
/// the bindings done in order (open, save, close and reset), and the tree's key list
/// written from the keys and the remap as they now are: each action's keys as text (`InputWord::ToDisplayText`
/// 0x00881090 over the key records `BuildKeyNames` 0x00882680 reads from the install, written again when the keys,
/// `SwapMouseButtons` or the talk table change), its description (the talk table's text of `AddAction`'s string), its
/// two remapping flags and the last report (`RemappingError`).
pub fn key_remap(
    tree: Res<SharedTree>,
    install: Res<crate::world::level::Install>,
    talks: Option<Res<crate::conversation::dialogue::talks::Talks>>,
    mut keys: ResMut<crate::input::ActionKeys>,
    mut remap: ResMut<crate::input::bindings::KeyRemap>,
    settings: Option<Res<crate::settings::Settings>>,
    mut backup: Local<Option<paragon_core::input::bindings::ActionKeys>>,
    mut records: Local<Option<paragon_core::input::tables::KeyRecords>>,
    mut shown: Local<Option<(bool, bool, usize)>>,
) {
    use paragon_core::input::tables::Action;
    let mut t = tree.lock();
    for message in t.remap_messages.drain(..) {
        remap.handle(message, &mut keys);
    }
    let options_file = settings.as_ref().and_then(|s| s.options_file.as_deref());
    for edit in t.key_edits.drain(..) {
        match edit {
            KeyEdit::Begin => *backup = Some(keys.0.clone()),
            KeyEdit::Save => {
                keys.save_key_bindings_at(options_file);
                *backup = None;
            }
            KeyEdit::Close => {
                if let Some(original) = backup.take() {
                    keys.restore_bindings(original);
                }
            }
            KeyEdit::Reset => keys.reset(crate::input::bindings::keymap_rows(&install.0)),
        }
    }
    let talk = |id: u32| talks.as_ref().and_then(|talks| talks.string(id));
    let string = |id: u32| talk(id).unwrap_or_default();
    if t.key_descriptions.is_empty() && talks.is_some() {
        t.key_descriptions = Action::ALL
            .into_iter()
            .map(|a| (a.name().to_owned(), a.description().map_or_default(string)))
            .collect();
    }
    for custom in keys.custom_actions() {
        t.key_descriptions
            .entry(custom.name.clone())
            .or_insert_with(|| custom.label.clone());
    }
    let records = &*records.get_or_insert_with(|| key_records(&install.0));
    // `ToDisplayText` reads the option as it is when it runs (0x00881127).
    let swapped = t.options.number("ControlOptions.SwapMouseButtons") != 0.0;
    let custom_count = keys.custom_actions().count();
    let now = (swapped, talks.is_some(), custom_count);
    if keys.is_changed() || t.keys.is_empty() || *shown != Some(now) {
        *shown = Some(now);
        for action in Action::ALL {
            let text = |slot| keys.get(action, slot).display_text(records, swapped, talk);
            let labels = [text(0), text(1)];
            if let Some(shown) = t.keys.get_mut(action.name()) {
                *shown = labels;
            } else {
                t.keys.insert(action.name().to_owned(), labels);
            }
        }
        for custom in keys.custom_actions() {
            let text = |slot| keys.get_custom(&custom.name, slot).display_text(records, swapped, talk);
            let labels = [text(0), text(1)];
            if let Some(shown) = t.keys.get_mut(&custom.name) {
                *shown = labels;
            } else {
                t.keys.insert(custom.name.clone(), labels);
            }
        }
        let expected_len = Action::ALL.len() + custom_count;
        if t.keys.len() > expected_len {
            t.keys.retain(|name, _| {
                Action::ALL.iter().any(|action| action.name() == name) || keys.has_custom_action(name)
            });
        }
    }
    if remap.is_changed() {
        if t.remapping != remap.0 {
            t.remapping.clone_from(&remap.0);
        }
        if let Some(cleared) = &remap.custom_cleared {
            t.remapping_error = format!("{cleared} {}", string(paragon_core::input::bindings::KEY_CLEARED_TEXT));
        } else if let Some(error) = remap.error {
            t.remapping_error = error.text(string);
        } else {
            t.remapping_error.clear();
        }
    }
}

/// The key records `BuildKeyNames` (0x00882680) makes: each named key's display name, the string id in its row of the
/// install's inputmap table (`InputMappings`, worksheet 0x10B); a string id below 0 is none, as the talk table has no
/// string for it.
fn key_records(install: &paragon_assets::Index) -> paragon_core::input::tables::KeyRecords {
    use paragon_core::input::tables::{INPUT_MAPPINGS_COLUMN, INPUT_MAPPINGS_TABLE, KeyRecords};
    KeyRecords::build(|row| {
        install
            .worksheet_cell(INPUT_MAPPINGS_TABLE, row, INPUT_MAPPINGS_COLUMN)
            .ok()
            .and_then(|cell| cell.number())
            .and_then(|id| u32::try_from(id as i64).ok())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// OnWindowMessage 0x00414970: Alt+Enter is WM_SYSKEYUP of VK_RETURN (0x00414E76), Enter let go with an Alt held
    /// (either one); Enter alone, Alt alone, or Enter let go after Alt are not it.
    #[test]
    fn on_window_message_0x00414970_alt_enter_is_enter_let_go_with_alt_held() {
        // The keys after `held` were pressed, a frame passed, and `let_go` were released.
        let keys = |held: &[KeyCode], let_go: &[KeyCode]| {
            let mut keys = ButtonInput::<KeyCode>::default();
            held.iter().for_each(|k| keys.press(*k));
            keys.clear();
            let_go.iter().for_each(|k| keys.release(*k));
            keys
        };
        for alt in [KeyCode::AltLeft, KeyCode::AltRight] {
            assert!(
                alt_enter_released(&keys(&[alt, KeyCode::Enter], &[KeyCode::Enter])),
                "{alt:?}"
            );
        }
        let cases: [(&str, &[KeyCode], &[KeyCode]); 3] = [
            ("Enter alone", &[KeyCode::Enter], &[KeyCode::Enter]),
            ("Alt alone", &[KeyCode::AltLeft], &[]),
            (
                "Alt let go first",
                &[KeyCode::AltLeft, KeyCode::Enter],
                &[KeyCode::AltLeft, KeyCode::Enter],
            ),
        ];
        for (case, held, let_go) in cases {
            assert!(!alt_enter_released(&keys(held, let_go)), "{case}");
        }
    }

    /// `PlatformWin32::OnWindowMessage` (0x00414970, `PlatformWin32.cpp:715-722`) sends `CommitOptionsMessage`
    /// (`CClientOptions::HandleMessage` 0x005E6B60, `CClientOptions.cpp:308-309,968-970`), which saves both
    /// `DragonAge.ini` and key bindings (`KeyEdit::Save`).
    #[test]
    fn alt_enter_commits_options_and_queues_key_bindings_save() {
        let dir = std::env::temp_dir().join(format!("paragon-alt-enter-commit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let options_file = dir.join("DragonAge.ini");

        let tree = SharedTree::default();
        {
            let mut t = tree.lock();
            t.options = Options::from_texts(Some("[VideoOptions]\nFullScreen=0\n"), None);
            t.options.backup();
        }
        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::AltLeft);
        keys.press(KeyCode::Enter);
        keys.clear();
        keys.release(KeyCode::Enter);

        let mut app = App::new();
        app.insert_resource(keys)
            .insert_resource(tree.clone())
            .insert_resource(crate::settings::Settings {
                options_file: Some(options_file.clone()),
                ..default()
            })
            .add_systems(Update, alt_enter);
        app.update();

        {
            let mut t = tree.lock();
            assert_eq!(t.options.number("VideoOptions.FullScreen"), 1.0);
            assert_eq!(t.options.revert(), 0, "committed fullscreen toggle survives revert");
            assert_eq!(t.key_edits, vec![KeyEdit::Save]);
        }
        let written = std::fs::read_to_string(&options_file).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(written.contains("FullScreen=1"), "{written}");
    }

    /// ShowGore moved on the screen reaches the creatures only at OK. [ApplyChangedOptions 0x005E1370: ApplyGoreLevel on
    /// every creature where ShowGore changed; HandleMessage_CommitOptionsMessage 0x005E6B60]
    #[test]
    fn gore_moved_on_the_screen_waits_for_ok() {
        let Some(game) = crate::test_support::game() else {
            return;
        };
        let tree = SharedTree::default();
        tree.lock().options = Options::from_texts(Some("[GameOptions]\nShowGore=1\n"), None);
        tree.lock().options.backup();
        tree.lock().options.set("GameOptions.ShowGore", "0");
        let mut app = App::new();
        paragon_core::world::World::install(app.world_mut());
        app.insert_resource(tree.clone())
            .init_resource::<Volumes>()
            .init_resource::<crate::render::display_gamma::GammaOption>()
            .insert_resource(crate::world::level::MaterialDefinitions(
                paragon_assets::Materials::open(&game).unwrap().into(),
            ))
            .insert_resource(crate::render::shadow::Quality(default()))
            .init_resource::<paragon_core::rendering::frame_effects::FrameEffects>()
            .add_systems(Update, apply);
        app.update();
        assert!(
            app.world().resource::<paragon_core::gui::Interface>().show_gore,
            "moved, not kept"
        );
        let notified = |app: &App| {
            paragon_core::world::World::from_ecs(app.world())
                .has_queued(paragon_core::scripting::event_types::options_changed::KIND)
        };
        assert!(!notified(&app));
        tree.lock().options.commit_options_message();
        app.update();
        assert!(notified(&app));
        assert!(
            !app.world().resource::<paragon_core::gui::Interface>().show_gore,
            "kept at OK"
        );
    }

    #[test]
    fn options_changed_uses_the_core_event_queue_order() {
        use bevy::ecs::system::RunSystemOnce;
        use paragon_core::scripting::events::{EventData, Queued};
        use paragon_core::world::resources::EventQueue;

        let mut rules = paragon_core::world::World::default();
        let module = rules.module();
        assert!(rules.get(module).is_some());
        let now = rules.world_ms();
        let entries = [(now, 10, None), (now + 5, 11, Some(0)), (now + 10, 12, None)];
        let waiting = || {
            EventQueue(
                entries
                    .iter()
                    .map(|&(at, kind, off)| {
                        let event = EventData {
                            creator: module,
                            target: module,
                            ..EventData::new(kind)
                        };
                        (
                            module,
                            Queued {
                                at,
                                event,
                                script: None,
                            },
                            module,
                            off,
                        )
                    })
                    .collect(),
            )
        };

        rules.ecs_mut().insert_resource(waiting());
        rules
            .ecs_mut()
            .run_system_once(|mut commands: Commands| commands.queue(notify_module))
            .unwrap();
        let queue = &rules.ecs().resource::<EventQueue>().0;
        let kind = paragon_core::scripting::event_types::options_changed::KIND;
        assert_eq!(
            queue.iter().map(|(_, q, _, _)| q.event.kind).collect::<Vec<_>>(),
            [10, 11, kind, 12]
        );
        let (to, queued, caller, off) = &queue[2];
        assert_eq!(
            (*to, queued.at, queued.event.creator, *caller, *off),
            (module, now, module, module, None)
        );
        assert_eq!(queued.script, None);
    }

    fn texture_pack(value: &str) -> Options {
        Options::from_texts(Some(&format!("[VideoOptions]\nTexturePack={value}\n")), None)
    }

    /// CClientOptions::ApplyChangedOptions 0x005E1370: a changed TexturePack hands SetTextureQuality 0x00459060 the
    /// option as read (0x005E1CC8 reads +0x4A0, 0x005E1CCE calls it, nothing clamps between), and an unchanged one
    /// calls nothing (0x005E1CBC). One test, as the quality is the process's.
    #[test]
    fn client_options_apply_changed_options_0x005e1370_hands_a_changed_texture_pack_to_set_texture_quality() {
        paragon_assets::set_texture_quality(2);
        assert_eq!(apply_changed_texture_pack(&texture_pack("0")), Some(0));
        assert_eq!(paragon_assets::texture_quality(), 0);
        assert_eq!(
            apply_changed_texture_pack(&texture_pack("0")),
            None,
            "unchanged: no call"
        );
        assert_eq!(paragon_assets::texture_quality(), 0);
        assert_eq!(apply_changed_texture_pack(&texture_pack("1")), Some(1));
        assert_eq!(
            apply_changed_texture_pack(&texture_pack("3")),
            Some(3),
            "the option as read, not clamped"
        );
        assert_eq!(paragon_assets::texture_quality(), 3);
        paragon_assets::set_texture_quality(2);
    }

    #[test]
    fn options_close_restores_uncommitted_keys_and_keeps_a_failed_save_for_retry() {
        use crate::input::{ActionKeys, bindings::KeyRemap};
        use crate::ui::gui::dispatch::Cx;
        use paragon_core::input::{tables::Action, word::InputWord};
        use std::fs;

        let dir = std::env::temp_dir().join(format!("paragon-options-key-retry-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let options = dir.join("options.ini");
        let file = dir.join("KeyBindings.ini");
        let install = std::sync::Arc::new(paragon_assets::Index::build(&dir, None, None).unwrap());
        let tree = SharedTree::default();
        let action = Action::ToggleJournal;
        let (initial, f) = (InputWord::key(0x25), InputWord::key(0x21));
        let mut keys = ActionKeys::default();
        keys.set_key(action, 0, initial);
        let mut app = App::new();
        app.insert_resource(tree.clone())
            .insert_resource(crate::world::level::Install(install.clone()))
            .insert_resource(crate::settings::Settings {
                options_file: Some(options.clone()),
                ..default()
            })
            .insert_resource(keys)
            .init_resource::<KeyRemap>()
            .add_systems(Update, key_remap);
        let mut cx = Cx {
            tree: &tree,
            world: &mut default(),
            install: &install,
            cache: &mut default(),
            talks: &default(),
            job: &mut default(),
            chargen: &mut default(),
        };
        let ok = || {
            assert!(message_with_options(
                "ClientOptions.CommitOptions",
                &tree,
                None,
                Some(&options)
            ));
        };

        // Cancel restores the opening value even when there is no Paragon file.
        show(&mut cx);
        app.update();
        app.world_mut().resource_mut::<ActionKeys>().set_key(action, 0, f);
        close(&mut cx);
        app.update();
        assert_eq!(app.world().resource::<ActionKeys>().get(action, 0), initial);

        show(&mut cx);
        app.update();
        app.world_mut()
            .resource_mut::<ActionKeys>()
            .set_keymap_active("photo_cam", true);
        assert!(message_with_options(
            "ClientOptions.RestoreDefaults 2",
            &tree,
            None,
            Some(&options)
        ));
        close(&mut cx);
        app.update();
        let restored = app.world().resource::<ActionKeys>();
        assert_eq!(restored.get(action, 0), initial);
        assert!(restored.is_keymap_active("photo_cam"));

        // Block the write, then make the previous file readable again before the screen closes.
        show(&mut cx);
        app.update();
        app.world_mut().resource_mut::<ActionKeys>().set_key(action, 0, f);
        fs::create_dir(&file).unwrap();
        ok();
        app.update();
        fs::remove_dir(&file).unwrap();
        fs::write(&file, "[Key Bindings]\nToggleJournal_0=Keyboard::Button_J\n").unwrap();
        close(&mut cx);
        app.update();
        assert_eq!(app.world().resource::<ActionKeys>().get(action, 0), f);

        show(&mut cx);
        app.update();
        ok();
        close(&mut cx);
        app.update();
        let saved = fs::read_to_string(file).unwrap();
        fs::remove_dir_all(dir).unwrap();
        assert!(saved.lines().any(|line| line == "ToggleJournal_0=Keyboard::Button_F"));
    }

    #[test]
    fn ray_ao_switches_sliders_and_links_path_tracing() {
        use crate::render::enhancements::{KEY_AO, KEY_GI, KEY_PATH_TRACING, KEY_RAY_AO, KEY_RAY_QUALITY};
        let tree = SharedTree::default();
        for key in [KEY_AO, KEY_RAY_AO, KEY_RAY_QUALITY, KEY_PATH_TRACING, KEY_GI] {
            tree.lock().mod_options.insert(key.into(), "0".into());
        }
        let edit = |key: &str, value: &str| {
            assert!(message_with_options(
                &format!("ClientOptions.SetClientOptionMessage {key} {value}"),
                &tree,
                None,
                None
            ));
        };
        edit(KEY_RAY_QUALITY, "1");
        assert!(tree.lock().mod_option_changes.is_empty());
        edit(KEY_PATH_TRACING, "1");
        assert_eq!(tree.lock().mod_options[KEY_RAY_AO], "1");
        assert_eq!(tree.lock().mod_options[KEY_GI], "1");
        edit(KEY_GI, "3");
        assert_eq!(tree.lock().mod_options[KEY_PATH_TRACING], "1");
        edit(KEY_GI, "0");
        assert_eq!(tree.lock().mod_options[KEY_PATH_TRACING], "0");
        edit(KEY_AO, "3");
        assert_eq!(tree.lock().mod_options[KEY_AO], "0");
        edit(KEY_RAY_QUALITY, "2");
        edit(KEY_PATH_TRACING, "0");
        assert_eq!(tree.lock().mod_options[KEY_RAY_AO], "1");
        edit(KEY_PATH_TRACING, "1");
        edit(KEY_RAY_AO, "0");
        assert_eq!(tree.lock().mod_options[KEY_PATH_TRACING], "0");
        edit(KEY_AO, "1");
        assert_eq!(tree.lock().mod_options[KEY_AO], "1");
        assert_eq!(tree.lock().mod_options[KEY_RAY_QUALITY], "2");
    }

    #[test]
    fn options_menu_cancel_reverts_mod_options_and_commit_marks_only_changed_mod_dirty() {
        use paragon_plugin::options::{ModOptionEntry, ModOptionSection, ModOptionsRegistry, ModOptionsTab};

        let mut rules = paragon_core::world::World::default();
        let mut registry = ModOptionsRegistry::default();
        registry.register_section(ModOptionSection {
            mod_id: "mod_a".into(),
            title: "Mod A".into(),
            tab: ModOptionsTab::Paragon,
            column: None,
            entries: vec![ModOptionEntry::toggle("OptA", "A", "", false)],
        });
        registry.register_section(ModOptionSection {
            mod_id: "mod_b".into(),
            title: "Mod B".into(),
            tab: ModOptionsTab::Paragon,
            column: None,
            entries: vec![ModOptionEntry::toggle("OptB", "B", "", false)],
        });
        rules.ecs_mut().insert_resource(registry);

        let tree = SharedTree::default();
        {
            let mut t = tree.lock();
            for (k, v) in rules.ecs().resource::<ModOptionsRegistry>().client_option_tokens() {
                t.mod_options.insert(k, v);
            }
        }
        let dir = std::env::temp_dir().join(format!("paragon_options_tx_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let install = paragon_assets::Index::build(&dir, None, None).unwrap();
        let mut cache = crate::scripting::ScriptCache::default();
        let talks = crate::conversation::dialogue::talks::Talks::default();
        let mut job = crate::ui::saves::SaveJob::default();
        let mut chargen = crate::ui::gui::chargen_messages::CharGenState::default();

        // 1. Open -> edit OptA (applied live) + edit OptB (same-frame queued) -> Cancel (close): both revert, zero dirty.
        {
            let mut cx = crate::ui::gui::dispatch::Cx {
                tree: &tree,
                world: &mut rules,
                install: &install,
                cache: &mut cache,
                talks: &talks,
                job: &mut job,
                chargen: &mut chargen,
            };
            show(&mut cx);
        }
        assert!(message_with_options(
            "ClientOptions.SetClientOptionMessage OptA 1",
            &tree,
            Some(&mut rules),
            None
        ));
        rules
            .ecs_mut()
            .resource_mut::<ModOptionsRegistry>()
            .handle_client_option_message("OptA", "1", false);
        assert!(message_with_options(
            "ClientOptions.SetClientOptionMessage OptB 1",
            &tree,
            Some(&mut rules),
            None
        ));
        assert!(!rules.ecs().resource::<ModOptionsRegistry>().is_dirty());
        {
            let mut cx = crate::ui::gui::dispatch::Cx {
                tree: &tree,
                world: &mut rules,
                install: &install,
                cache: &mut cache,
                talks: &talks,
                job: &mut job,
                chargen: &mut chargen,
            };
            close(&mut cx);
        }
        let reg = rules.ecs().resource::<ModOptionsRegistry>();
        assert_eq!(reg.get_bool("mod_a", "OptA"), Some(false));
        assert_eq!(reg.get_bool("mod_b", "OptB"), Some(false));
        assert!(!reg.is_dirty());
        {
            let t = tree.lock();
            assert!(t.mod_option_changes.is_empty());
            assert_eq!(t.mod_options.get("OptA").map(String::as_str), Some("0"));
            assert_eq!(t.mod_options.get("OptB").map(String::as_str), Some("0"));
        }

        // 2. Open -> edit OptA (same-frame queued) -> CommitOptions -> close: persists OptA and marks only mod_a dirty.
        {
            let mut cx = crate::ui::gui::dispatch::Cx {
                tree: &tree,
                world: &mut rules,
                install: &install,
                cache: &mut cache,
                talks: &talks,
                job: &mut job,
                chargen: &mut chargen,
            };
            show(&mut cx);
        }
        assert!(message_with_options(
            "ClientOptions.SetClientOptionMessage OptA 1",
            &tree,
            Some(&mut rules),
            None
        ));
        assert!(message_with_options(
            "ClientOptions.CommitOptions",
            &tree,
            Some(&mut rules),
            Some(&dir.join("DragonAge.ini"))
        ));
        {
            let mut cx = crate::ui::gui::dispatch::Cx {
                tree: &tree,
                world: &mut rules,
                install: &install,
                cache: &mut cache,
                talks: &talks,
                job: &mut job,
                chargen: &mut chargen,
            };
            close(&mut cx);
        }
        let mut reg = rules.ecs_mut().resource_mut::<ModOptionsRegistry>();
        assert_eq!(reg.get_bool("mod_a", "OptA"), Some(true));
        assert_eq!(reg.get_bool("mod_b", "OptB"), Some(false));
        assert_eq!(
            reg.take_dirty_mods(),
            std::collections::BTreeSet::from(["mod_a".to_owned()])
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn apply_updates_mouse_buttons_mouse_options_and_platform_full_screen_live() {
        use crate::input::controls::{MouseButtons, MouseOptions};
        use bevy::window::{CursorGrabMode, CursorOptions, Monitor, PrimaryMonitor, PrimaryWindow, VideoMode};
        use paragon_core::app::platform::Platform as CorePlatform;

        let Some(game) = crate::test_support::game() else {
            return;
        };
        let mut app = App::new();
        let tree = SharedTree::default();
        tree.lock().options = Options::from_texts(
            Some(
                "[ControlOptions]\nSwapMouseButtons=0\nMouseSensitivity=0.5\nMouseZoomSensitivity=0.5\nInvertXAxis=0\nInvertYAxis=0\n[GameOptions]\nScreenEdgePanning=0\n[VideoOptions]\nFullScreen=1\nResolutionWidth=1280\nResolutionHeight=720\n",
            ),
            None,
        );
        app.insert_resource(tree.clone())
            .init_resource::<Volumes>()
            .init_resource::<crate::render::display_gamma::GammaOption>()
            .insert_resource(crate::world::level::MaterialDefinitions(
                paragon_assets::Materials::open(&game).unwrap().into(),
            ))
            .init_resource::<paragon_core::rendering::frame_effects::FrameEffects>()
            .insert_resource(crate::render::shadow::Quality(default()))
            .init_resource::<paragon_core::gui::Interface>()
            .insert_resource(MouseButtons {
                act: MouseButton::Right,
                select: MouseButton::Left,
            })
            .insert_resource(MouseOptions {
                sensitivity: 0.5,
                invert_x: false,
                invert_y: false,
                zoom_sensitivity: 0.5,
                edge_panning: false,
            })
            .insert_resource(crate::Platform(CorePlatform {
                full_screen: true,
                clipped: true,
            }))
            .add_systems(Update, apply);

        let window_entity = app
            .world_mut()
            .spawn((
                Window::default(),
                CursorOptions {
                    grab_mode: CursorGrabMode::Confined,
                    ..default()
                },
                PrimaryWindow,
            ))
            .id();
        app.world_mut().spawn((
            Monitor {
                name: None,
                physical_height: 1080,
                physical_width: 1920,
                physical_position: IVec2::ZERO,
                refresh_rate_millihertz: Some(60_000),
                scale_factor: 1.0,
                video_modes: vec![VideoMode {
                    physical_size: UVec2::new(1280, 720),
                    bit_depth: 32,
                    refresh_rate_millihertz: 60_000,
                }],
            },
            PrimaryMonitor,
        ));

        // 1. Live mouse button & option edits apply immediately without restart.
        {
            let mut t = tree.lock();
            t.options.set("ControlOptions.SwapMouseButtons", "1");
            t.options.set("ControlOptions.MouseSensitivity", "0.9");
            t.options.set("ControlOptions.MouseZoomSensitivity", "0.8");
            t.options.set("ControlOptions.InvertXAxis", "1");
            t.options.set("ControlOptions.InvertYAxis", "1");
            t.options.set("GameOptions.ScreenEdgePanning", "1");
        }
        app.update();
        let buttons = app.world().resource::<MouseButtons>();
        assert_eq!((buttons.act, buttons.select), (MouseButton::Left, MouseButton::Right));
        let mouse = app.world().resource::<MouseOptions>();
        assert_eq!(mouse.sensitivity, 0.9);
        assert_eq!(mouse.zoom_sensitivity, 0.8);
        assert!(mouse.invert_x && mouse.invert_y && mouse.edge_panning);

        // 2. Display mode toggle (Fullscreen -> Windowed) updates Platform::full_screen and unclips cursor.
        {
            let mut t = tree.lock();
            t.options.toggle_full_screen();
            t.options.commit_options_message();
        }
        app.update();
        let platform = app.world().resource::<crate::Platform>().0;
        assert!(!platform.full_screen);
        assert!(!platform.clipped);
        assert_eq!(
            app.world().get::<CursorOptions>(window_entity).unwrap().grab_mode,
            CursorGrabMode::None
        );

        // 3. Toggling back to Fullscreen updates Platform::full_screen and confines cursor.
        {
            let mut t = tree.lock();
            t.options.toggle_full_screen();
            t.options.commit_options_message();
        }
        app.update();
        let platform = app.world().resource::<crate::Platform>().0;
        assert!(platform.full_screen);
        assert!(platform.clipped);
        assert_eq!(
            app.world().get::<CursorOptions>(window_entity).unwrap().grab_mode,
            CursorGrabMode::Confined
        );

        // 4. `apply` syncs `ScreenResList` to the primary monitor's physical size (1920x1080), omitting oversized modes.
        let t = tree.lock();
        let labels: Vec<String> = (0..t.options.count("ScreenResList").unwrap())
            .map(|i| t.options.get(&["ScreenResList", &i.to_string()]).unwrap())
            .collect();
        assert_eq!(labels, ["1280 x 720 (16:9)", "1600 x 900 (16:9)", "1920 x 1080 (16:9)"]);
    }

    /// Switching to an ultrawide windowed resolution (e.g. 32:9 `5120x1440` or `3840x1080`) in-game must resize
    /// the primary window to the exact requested dimensions instead of snapping to the monitor's 16:10/16:9
    /// hardware video modes (matching startup's `WindowedSize::Kept`).
    #[test]
    fn apply_display_change_keeps_exact_ultrawide_windowed_size() {
        use bevy::window::{Monitor, VideoMode, WindowResolution};
        use paragon_core::gui::panels::options::DisplayMode;

        let mut app = App::new();
        let window_entity = app
            .world_mut()
            .spawn(Window {
                resolution: WindowResolution::new(1920, 1080),
                ..default()
            })
            .id();
        let monitor = Monitor {
            name: None,
            physical_width: 3456,
            physical_height: 2234,
            physical_position: IVec2::ZERO,
            refresh_rate_millihertz: Some(60_000),
            scale_factor: 2.0,
            video_modes: vec![
                VideoMode {
                    physical_size: UVec2::new(3456, 2234),
                    bit_depth: 32,
                    refresh_rate_millihertz: 60_000,
                },
                VideoMode {
                    physical_size: UVec2::new(1920, 1200),
                    bit_depth: 32,
                    refresh_rate_millihertz: 60_000,
                },
            ],
        };

        let mut system = IntoSystem::into_system(move |mut commands: Commands, mut windows: Query<&mut Window>| {
            let mut window = windows.get_mut(window_entity).unwrap();
            apply_display_change(
                &mut commands,
                &mut window,
                DisplayChange::Mode(DisplayMode {
                    width: 5120,
                    height: 1440,
                    windowed: true,
                }),
                false,
                paragon_types::options::FpsLimit::Off,
                &monitor,
            );
        });
        system.initialize(app.world_mut());
        system.run((), app.world_mut()).unwrap();
        system.apply_deferred(app.world_mut());
        let window = app.world().get::<Window>(window_entity).unwrap();
        assert_eq!(
            (window.resolution.physical_width(), window.resolution.physical_height()),
            (5120, 1440)
        );
    }

    #[cfg(feature = "gui")]
    #[test]
    fn paragon_tab_places_gameplay_and_debug_left_and_graphics_right_in_optionsmenu() {
        use paragon_plugin::options::ModOptionsRegistry;

        let Some(index) = crate::test_support::install() else {
            return;
        };
        let bytes = index.read("optionsmenu.gfx").expect("read optionsmenu.gfx");
        let (swf, _) = paragon_gui::gfx::to_swf(&bytes, &mut |_| None).expect("convert optionsmenu.gfx");
        let prepared = paragon_gui::options_movie::prepare_paragon_tab(&swf).expect("prepare Paragon tab");

        let mut app = App::new();
        app.init_resource::<ModOptionsRegistry>()
            .insert_resource(crate::render::enhancements::GraphicsEnhancements::default())
            .add_systems(
                Startup,
                (
                    crate::mods::gameplay_options::register_options,
                    crate::ui::ui_scale::register_options,
                    crate::ui::stats_overlay::register_options,
                    crate::render::enhancements::register_graphics_options,
                )
                    .chain(),
            );
        app.update();

        let original_gamma =
            paragon_gui::patch::find_instance(&prepared, "OptGamma_mc").expect("original Video Gamma control");
        let original_vsync =
            paragon_gui::patch::find_instance(&prepared, "OptVSync_mc").expect("original Video VSync control");
        let original_fbfx =
            paragon_gui::patch::find_instance(&prepared, "OptFBFX_mc").expect("original Video FBFX control");

        let mut sections = app.world().resource::<ModOptionsRegistry>().native_option_sections();
        // Match runtime `native_options::inject_builtin_client_options` (adds `Skip intro movies` to Interface).
        if let Some(interface) = sections.iter_mut().find(|s| s.title == "Interface") {
            interface
                .toggles
                .insert(0, crate::mods::gameplay_options::intro_movies_toggle());
        }
        assert_eq!(sections.len(), 4);
        let (patched, shown) =
            paragon_gui::options_movie::add_sections(&prepared, &sections).expect("patch Paragon sections");
        assert_eq!(shown, vec![true, true, true, true], "all 4 Paragon sections must fit");

        // Video tab must stay untouched when no sections target ModOptionsTab::Video.
        let patched_gamma =
            paragon_gui::patch::find_instance(&patched, "OptGamma_mc").expect("Video Gamma control preserved");
        let patched_vsync =
            paragon_gui::patch::find_instance(&patched, "OptVSync_mc").expect("Video VSync control preserved");
        let patched_fbfx =
            paragon_gui::patch::find_instance(&patched, "OptFBFX_mc").expect("Video FBFX control preserved");
        assert_eq!(
            (patched_gamma.sprite, patched_gamma.x, patched_gamma.y),
            (original_gamma.sprite, original_gamma.x, original_gamma.y)
        );
        assert_eq!(
            (patched_vsync.sprite, patched_vsync.x, patched_vsync.y),
            (original_vsync.sprite, original_vsync.x, original_vsync.y)
        );
        assert_eq!(
            (patched_fbfx.sprite, patched_fbfx.x, patched_fbfx.y),
            (original_fbfx.sprite, original_fbfx.x, original_fbfx.y)
        );

        let gameplay = paragon_gui::patch::find_instance(&patched, "OptControlledCharacterTactics_mc")
            .expect("Gameplay checkbox placed");
        let detailed_stats = paragon_gui::patch::find_instance(&patched, "OptDetailedStats_mc")
            .expect("Gameplay Detailed stats checkbox placed");
        let tap_to_highlight = paragon_gui::patch::find_instance(&patched, "OptTapToHighlight_mc")
            .expect("Gameplay Tap to highlight checkbox placed");
        let ui_scale =
            paragon_gui::patch::find_instance(&patched, "Optui_scale_mc").expect("Interface UI Scale slider placed");
        let font_scale = paragon_gui::patch::find_instance(&patched, "Optfont_scale_mc")
            .expect("Interface Font Scale slider placed");
        let show_stats =
            paragon_gui::patch::find_instance(&patched, "OptShowStats_mc").expect("Debug Show stats checkbox placed");
        let enable_console = paragon_gui::patch::find_instance(&patched, "OptEnableConsole_mc")
            .expect("Debug Enable console commands checkbox placed");
        assert_eq!(gameplay.sprite, detailed_stats.sprite);
        assert_eq!(gameplay.sprite, tap_to_highlight.sprite);
        assert!(
            gameplay.y < detailed_stats.y && detailed_stats.y < tap_to_highlight.y,
            "Gameplay checkboxes should stack in order"
        );
        assert_eq!(
            gameplay.sprite, ui_scale.sprite,
            "Gameplay and Interface should share the Paragon left column"
        );
        assert_eq!(
            ui_scale.sprite, font_scale.sprite,
            "UI Scale and Font Scale should share the Paragon left column"
        );
        assert_eq!(
            gameplay.sprite, show_stats.sprite,
            "Gameplay, Interface, and Debug should share the Paragon left column"
        );
        assert_eq!(
            show_stats.sprite, enable_console.sprite,
            "Debug Show stats and Enable console commands should share the Paragon left column"
        );
        assert_eq!(
            font_scale.y - ui_scale.y,
            41,
            "UI Scale and Font Scale sliders should use consistent vanilla 41px slider pitch"
        );
        assert!(
            ui_scale.y > tap_to_highlight.y
                && font_scale.y > ui_scale.y
                && show_stats.y > font_scale.y
                && enable_console.y > show_stats.y,
            "Interface ({}, {}) should sit below Gameplay ({}, {}, {}) and above Debug ({}, {})",
            ui_scale.y,
            font_scale.y,
            gameplay.y,
            detailed_stats.y,
            tap_to_highlight.y,
            show_stats.y,
            enable_console.y
        );

        let hdr = paragon_gui::patch::find_instance(&patched, "OptHdrOutput_mc").expect("HDR toggle placed");
        let lens_flare =
            paragon_gui::patch::find_instance(&patched, "OptLensFlare_mc").expect("Lens flare toggle placed");
        let realtime_shadows = paragon_gui::patch::find_instance(&patched, "OptRealtimeShadows_mc")
            .expect("Real-time shadows toggle placed");
        let smaa = paragon_gui::patch::find_instance(&patched, "OptEnhancedSmaa_mc")
            .expect("SMAA anti-aliasing toggle placed");
        let distant_fog =
            paragon_gui::patch::find_instance(&patched, "OptDistantFog_mc").expect("Distant fog toggle placed");
        let lod_slider =
            paragon_gui::patch::find_instance(&patched, "OptLodDistance_mc").expect("LOD distance slider placed");
        let bloom_slider =
            paragon_gui::patch::find_instance(&patched, "OptEnhancedBloom_mc").expect("Bloom slider placed");
        let sharpening_slider =
            paragon_gui::patch::find_instance(&patched, "OptEnhancedSharpening_mc").expect("Sharpening slider placed");
        assert_ne!(
            gameplay.sprite, smaa.sprite,
            "Graphics should live in the opposite (right) Paragon column"
        );
        assert_eq!(hdr.sprite, lens_flare.sprite);
        assert_eq!(lens_flare.sprite, realtime_shadows.sprite);
        assert_eq!(hdr.sprite, smaa.sprite);
        assert_eq!(smaa.sprite, distant_fog.sprite);
        assert_eq!(smaa.sprite, lod_slider.sprite);
        assert_eq!(smaa.sprite, bloom_slider.sprite);
        assert_eq!(smaa.sprite, sharpening_slider.sprite);
        assert!(
            smaa.y < hdr.y
                && hdr.y < lens_flare.y
                && lens_flare.y < realtime_shadows.y
                && realtime_shadows.y < distant_fog.y,
            "SMAA, HDR, Lens flare, Real-time shadows, and Distant fog should stack in order"
        );
        assert!(
            lod_slider.y > distant_fog.y && bloom_slider.y > lod_slider.y && sharpening_slider.y > bloom_slider.y,
            "Graphics sliders should stack cleanly beneath the Distant fog toggle"
        );
    }

    #[test]
    fn options_menu_fps_limit_draft_cancel_commit_and_video_restore_defaults() {
        use crate::frame::fps_limit::FramePacer;
        use paragon_types::options::{FpsLimit, KEY_FPS_LIMIT};
        use std::sync::atomic::{AtomicU64, Ordering};

        static SEQ: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "paragon-options-fps-limit-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let options_file = dir.join("options.ini");
        let paragon_file = dir.join("paragon.ini");
        std::fs::write(&paragon_file, "[Launcher]\nGameDir = /games/dao\n").unwrap();

        let tree = SharedTree::default();
        let mut world = paragon_core::world::World::default();
        world.ecs_mut().insert_resource(FramePacer::new(FpsLimit::Off));
        world
            .ecs_mut()
            .insert_resource(paragon_plugin::options::ModOptionsRegistry::default());

        // Dragging FPS Limit creates a draft without changing the live limit or disk until OK.
        assert!(message_with_options(
            "ClientOptions.SetClientOptionMessage FpsLimit 4",
            &tree,
            Some(&mut world),
            Some(&options_file),
        ));
        assert_eq!(
            tree.lock().mod_options.get(KEY_FPS_LIMIT).map(String::as_str),
            Some("4")
        );
        assert_eq!(world.ecs().resource::<FramePacer>().limit(), FpsLimit::Off);
        assert_eq!(
            world.ecs().resource::<FramePacer>().draft(),
            Some(FpsLimit::Limited(60))
        );

        // Cancel/close discards draft and restores token.
        {
            let mut pacer = world.ecs_mut().resource_mut::<FramePacer>();
            pacer.clear_draft();
            tree.lock()
                .mod_options
                .insert(KEY_FPS_LIMIT.to_owned(), pacer.limit().to_choice().to_string());
        }
        assert_eq!(
            tree.lock().mod_options.get(KEY_FPS_LIMIT).map(String::as_str),
            Some("0")
        );
        assert!(!std::fs::read_to_string(&paragon_file).unwrap().contains("FpsLimit"));

        // Selecting 72 FPS (index 5) and clicking OK updates FramePacer, marks refresh dirty, and persists.
        assert!(message_with_options(
            "ClientOptions.SetClientOptionMessage FpsLimit 5",
            &tree,
            Some(&mut world),
            Some(&options_file),
        ));
        assert!(message_with_options(
            "ClientOptions.CommitOptions",
            &tree,
            Some(&mut world),
            Some(&options_file),
        ));
        assert_eq!(world.ecs().resource::<FramePacer>().limit(), FpsLimit::Limited(72));
        assert!(world.ecs_mut().resource_mut::<FramePacer>().take_refresh_dirty());
        let saved = std::fs::read_to_string(&paragon_file).unwrap();
        assert!(saved.contains("GameDir = /games/dao"), "saved={saved}");
        assert!(saved.contains("FpsLimit = 72"), "saved={saved}");

        // RestoreDefaults on Paragon tab (group 1) must NOT reset FPS Limit.
        assert!(message_with_options(
            "ClientOptions.RestoreDefaults 1",
            &tree,
            Some(&mut world),
            Some(&options_file),
        ));
        assert_eq!(world.ecs().resource::<FramePacer>().draft(), None);
        assert_eq!(
            tree.lock().mod_options.get(KEY_FPS_LIMIT).map(String::as_str),
            Some("5")
        );

        // RestoreDefaults on Video tab (group 4) + OK resets FPS Limit to Off and removes it from paragon.ini.
        assert!(message_with_options(
            "ClientOptions.RestoreDefaults 4",
            &tree,
            Some(&mut world),
            Some(&options_file),
        ));
        assert!(message_with_options(
            "ClientOptions.CommitOptions",
            &tree,
            Some(&mut world),
            Some(&options_file),
        ));
        assert_eq!(world.ecs().resource::<FramePacer>().limit(), FpsLimit::Off);
        assert_eq!(
            tree.lock().mod_options.get(KEY_FPS_LIMIT).map(String::as_str),
            Some("0")
        );
        let saved_after = std::fs::read_to_string(&paragon_file).unwrap();
        assert!(
            saved_after.contains("GameDir = /games/dao"),
            "saved_after={saved_after}"
        );
        assert!(!saved_after.contains("FpsLimit"), "saved_after={saved_after}");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
