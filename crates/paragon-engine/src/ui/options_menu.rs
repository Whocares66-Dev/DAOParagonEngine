//! The Options screen (issue #19): the game's own `optionsmenu` movie over the options (options.rs, which says where
//! the values are from and what takes effect).

use crate::audio::mixer::Volumes;
use crate::ui::gui::SharedTree;
use bevy::prelude::*;
use paragon_core::gui::panels::options::{DisplayChange, Options};
use paragon_core::scripting::events::{EventData, Queued};
use paragon_core::world::ActiveModule;
use paragon_core::world::resources::EventQueue;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object_table::Objects;
use paragon_core::world::state::timer::WorldClock;
use paragon_data::tables::Tables;

/// The client options' group of the Controls tab, whose save, read and restore are the key bindings' too
/// (`SaveGroupToIni` 0x005DE5B0, `CopyTabFrom` 0x005E49C0, `RestoreTabDefaults` 0x005E5F40 each test it for 2).
const CONTROLS_GROUP: i32 = 2;

/// The options' messages, and the Controls tab's remapping ones (core's `RemapMessage`, queued for [`key_remap`]).
/// False where the message is none of them.
pub fn message(message: &str, tree: &SharedTree) -> bool {
    message_with_options(message, tree, None, crate::ui::options::env_options_file().as_deref())
}

pub(crate) fn message_with_options(
    message: &str,
    tree: &SharedTree,
    world: Option<&mut paragon_core::world::World>,
    options_file: Option<&std::path::Path>,
) -> bool {
    {
        let mut t = tree.lock();
        if let Some(remap) = paragon_core::input::bindings::RemapMessage::parse_with_custom(message, |name| {
            t.key_descriptions.contains_key(name)
        }) {
            t.remap_messages.push(remap);
            return true;
        }
    }
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    match name {
        "ClientOptions.SetClientOptionMessage" => {
            if let Some((option, value)) = args.split_once(' ') {
                let mut t = tree.lock();
                if t.mod_options.contains_key(option) {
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
            crate::ui::options::commit_message_to(&mut t.options, options_file);
            // `SaveToDragonAgeIni` saves each group (0x005E6B90), the Controls tab's with `SaveKeyBindings`.
            t.key_file_asks.push(paragon_core::gui::tree::KeyFileAsk::Save);
            if let Some(world) = world {
                let in_combat = world.game_mode_controller().mode() == paragon_core::gui::GameMode::Combat;
                if let Some(mut registry) = world
                    .ecs_mut()
                    .get_resource_mut::<paragon_plugin::options::ModOptionsRegistry>()
                {
                    // Flush any same-frame queued mod edits/restores before committing so OK never loses them.
                    for (option, raw_value) in t.mod_option_changes.drain(..) {
                        if let Some(effective) = registry.handle_client_option_message(&option, &raw_value, in_combat)
                            && effective != raw_value
                        {
                            t.mod_options.insert(option, effective);
                        }
                    }
                    for group in t.mod_option_restores.drain(..) {
                        let tab = match group {
                            0 => Some(paragon_plugin::options::ModOptionsTab::Game),
                            1 => Some(paragon_plugin::options::ModOptionsTab::Paragon),
                            4 => Some(paragon_plugin::options::ModOptionsTab::Video),
                            _ => None,
                        };
                        if let Some(tab) = tab {
                            for (key, value) in registry.restore_tab_defaults(tab, in_combat) {
                                t.mod_options.insert(key, value);
                            }
                        }
                    }
                    registry.commit();
                }
            }
            true
        }
        "ClientOptions.RestoreDefaults" => {
            let group = args.trim().parse().unwrap_or(-1);
            let mut t = tree.lock();
            t.options.restore(group);
            t.mod_option_restores.push(group);
            // `RestoreTabDefaults` (0x005E5F40): the tab copied from the defaults (`CopyTabFrom`, which reads the key
            // bindings again for the Controls tab), then `ResetKeys` for it.
            if group == CONTROLS_GROUP {
                use paragon_core::gui::tree::KeyFileAsk;
                t.key_file_asks.extend([KeyFileAsk::Load, KeyFileAsk::Reset]);
            }
            true
        }
        _ => false,
    }
}

/// The screen's show (`GUIOptions::OnShow` 0x0072EBE0): the live values taken as the backup that a close puts back.
pub(crate) fn show(cx: &mut crate::ui::gui::dispatch::Cx) {
    cx.tree.lock().options.backup();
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
    // `RevertAll` (0x005E5F60) copies every group back (`CopyTabFrom` 0x005E49C0), the Controls tab's with
    // `LoadKeyBindings`: the keys as the file has them, so a remap not kept by OK is undone.
    t.key_file_asks.push(paragon_core::gui::tree::KeyFileAsk::Load);
    info!("gui: options closed, {changed} changed values put back");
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
    shadows: ResMut<'w, crate::render::shadow::Quality>,
    windows: Query<'w, 's, &'static mut Window, With<bevy::window::PrimaryWindow>>,
    monitors: Query<'w, 's, &'static bevy::window::Monitor, With<bevy::window::PrimaryMonitor>>,
    render_resolution: Option<ResMut<'w, crate::render::render_scale::RenderResolution>>,
    msaa: crate::render::render_path::GameMsaa<'w>,
    cameras: Query<'w, 's, &'static mut Msaa, With<crate::render::render_path::PathCamera>>,
}

/// What the options tell the rules ([`apply`]): the difficulty, an OK's OPTIONS_CHANGED, the gore and the loot's
/// shimmer, and the creatures' show distance.
struct OptionsTold {
    difficulty: i32,
    options_changed: bool,
    show_gore: bool,
    loot_shimmer: bool,
    creature_show_distance: f32,
}

#[derive(bevy::ecs::system::SystemParam)]
pub struct ModuleEvents<'w, 's> {
    module: Res<'w, ActiveModule>,
    table: Res<'w, Objects>,
    objects: Query<'w, 's, (), With<Object>>,
    clock: Res<'w, WorldClock>,
    queue: ResMut<'w, EventQueue>,
}

impl ModuleEvents<'_, '_> {
    fn options_changed(&mut self) {
        let module = self.module.0;
        if !self
            .table
            .entity(module)
            .is_some_and(|entity| self.objects.contains(entity))
        {
            return;
        }

        let mut event = EventData::new(96); // EVENT_TYPE_OPTIONS_CHANGED
        event.creator = module;
        event.target = module;
        let at = self.clock.world_ms();
        let (day, time_of_day) = self.clock.world_timer();
        let off = (time_of_day < 0).then_some(day);
        // AddEventNow delivers after events already due at this time, skipping out-of-range saved times.
        let queue = &mut self.queue.0;
        let index = queue
            .iter()
            .position(|(_, queued, _, off)| off.is_none() && queued.at > at)
            .unwrap_or(queue.len());
        queue.insert(
            index,
            (
                module,
                Queued {
                    at,
                    event,
                    script: None,
                },
                module,
                off,
            ),
        );
    }
}

/// Applies the app's options and updates the rules' interface and frame effects directly.
/// An OK also queues the module's OPTIONS_CHANGED event for the next world drain.
pub fn apply(
    frame: ApplyFrame,
    mut interface: ResMut<paragon_core::gui::Interface>,
    mut effects: ResMut<paragon_core::rendering::frame_effects::FrameEffects>,
    mut module_events: Option<ModuleEvents>,
    mut saved_cache: Local<Option<(u64, Options)>>,
) {
    let told = apply_options(frame, &mut saved_cache);
    if interface.game_difficulty != told.difficulty {
        interface.game_difficulty = told.difficulty;
    }
    if told.options_changed
        && let Some(events) = &mut module_events
    {
        events.options_changed();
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
    if let Some((_, saved)) = saved_cache.as_ref()
        && crate::render::frame::apply_changed_options(effects.bypass_change_detection(), saved)
    {
        effects.set_changed();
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
        mut windows,
        monitors,
        mut render_resolution,
        msaa,
        mut cameras,
    } = frame;
    let mut t = tree.lock();
    if !t.options.loaded() {
        t.options = crate::ui::options::load_from(settings.as_ref().and_then(|s| s.options_file.as_deref()));
    }
    let window = t.resolution;
    t.options.set_window(window);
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
        && let Some(change) = t.options.take_display_change()
    {
        let samples = msaa.select(saved);
        for mut camera in &mut cameras {
            camera.set_if_neq(samples);
        }
        if let DisplayChange::Mode(mode) = change
            && let Some(res) = render_resolution.as_deref_mut()
        {
            res.set_selected(UVec2::new(mode.width, mode.height));
        }
        apply_display_change(&mut primary, change, t.options.vsync(), monitor);
    }
    // The sun's shadow maps' flag and level, from the changed options (`ApplyChangedOptions` 0x005E1370:
    // `EnableShadows` -> `ShadowMaps::SetEnabled` 0x00451800, then the level -> `SetGraphicsDetailLevel` 0x00458EB0).
    let mut next = *shadows;
    next.0.apply_changed_options(saved);
    if next != *shadows {
        *shadows = next;
    }
    // `g_creatureShowDistance`, written by `SetGraphicsDetailLevel` (0x00459042) for the level it applied (a new world,
    // a load, takes it again).
    let creature_show_distance = paragon_core::world::objects::scene::creature_show_distance(shadows.0.detail());
    let detail = paragon_core::rendering::shadow_maps::graphics_detail_of(saved);
    definitions.set_detail(detail, &mut commands);
    OptionsTold {
        difficulty,
        options_changed,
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
/// - `D3DGraphicsDriver::SetDisplayMode` (0x0086ADF0): the window core's `device_window` answers with
///   `WindowedSize::Nearest` (main.rs `set_device_window`): windowed at the display's mode nearest the options' size,
///   at least 200 by 200, the window centred on the desktop (`SetWindowPos`); full screen, the device made exclusive at
///   the display mode `FindClosestDisplayResolution` (0x00866250) picks from the primary display's list (the default
///   adapter is the primary display). With no mode of the format listed, the window is left as it is.
fn apply_display_change(window: &mut Mut<Window>, change: DisplayChange, vsync: bool, monitor: &bevy::window::Monitor) {
    use bevy::window::{MonitorSelection, WindowPosition};
    use paragon_core::app::platform::{DeviceWindow, WindowedSize, device_window};
    let present_mode = if vsync {
        bevy::window::PresentMode::Fifo
    } else {
        bevy::window::PresentMode::AutoNoVsync
    };
    if window.present_mode != present_mode {
        window.present_mode = present_mode;
    }
    let DisplayChange::Mode(mode) = change else {
        return;
    };
    let device = device_window(
        mode,
        WindowedSize::Nearest,
        &crate::listed_modes(monitor),
        monitor.refresh_rate_millihertz,
    );
    if device.is_none() {
        // The missing mode logs a warning without writing to the window.
        crate::set_device_window(window.bypass_change_detection(), device, mode);
    } else {
        crate::set_device_window(window, device, mode);
    }
    if matches!(device, Some(DeviceWindow::Windowed { .. })) {
        let centered = WindowPosition::Centered(MonitorSelection::Primary);
        if window.position != centered {
            window.position = centered;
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
        crate::ui::options::commit_message_to(
            &mut t.options,
            settings.as_ref().and_then(|s| s.options_file.as_deref()),
        );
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
/// `KeyBindings.ini` done in order (OK's save, every close's read, Restore Defaults' reset), and the tree's key list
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
    mut records: Local<Option<paragon_core::input::tables::KeyRecords>>,
    mut shown: Local<Option<(bool, bool, usize)>>,
) {
    use paragon_core::gui::tree::KeyFileAsk;
    use paragon_core::input::tables::Action;
    let mut t = tree.lock();
    for message in t.remap_messages.drain(..) {
        remap.handle(message);
    }
    let options_file = settings.as_ref().and_then(|s| s.options_file.as_deref());
    for ask in t.key_file_asks.drain(..) {
        match ask {
            KeyFileAsk::Save => keys.save_key_bindings_at(options_file),
            KeyFileAsk::Load => keys.load_key_bindings_at(options_file),
            KeyFileAsk::Reset => keys.reset(crate::input::bindings::keymap_rows(&install.0)),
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
        tree.lock().options.commit_options_message();
        app.update();
        assert!(
            !app.world().resource::<paragon_core::gui::Interface>().show_gore,
            "kept at OK"
        );
    }

    #[test]
    fn options_changed_uses_the_core_event_queue_order() {
        use bevy::ecs::system::RunSystemOnce;
        use paragon_core::gui::panels::options::raise_options_changed;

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
        raise_options_changed(&mut rules);
        let expected = rules.ecs_mut().remove_resource::<EventQueue>().unwrap();
        rules.ecs_mut().insert_resource(waiting());
        rules
            .ecs_mut()
            .run_system_once(|mut events: ModuleEvents| events.options_changed())
            .unwrap();

        let records = |queue: &EventQueue| {
            queue
                .0
                .iter()
                .map(|(to, queued, caller, off)| {
                    (
                        *to,
                        queued.at,
                        queued.event.clone(),
                        queued.script.clone(),
                        *caller,
                        *off,
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(records(rules.ecs().resource::<EventQueue>()), records(&expected));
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
}
