//! The Options screen (issue #19): the game's own `optionsmenu` movie over the options (options.rs, which says where the values
//! are from and what takes effect).

use crate::audio::mixer::Volumes;
use crate::scripting::rules;
use crate::ui::gui::SharedTree;
use bevy::ecs::system::SystemState;
use bevy::prelude::*;
use paragon_core::gui::panels::options::{DisplayChange, DisplayMode, ListedMode, full_screen_mode};
use paragon_data::tables::Tables;

/// The client options' group of the Controls tab, whose save, read and restore are the key bindings' too
/// (`SaveGroupToIni` 0x005DE5B0, `CopyTabFrom` 0x005E49C0, `RestoreTabDefaults` 0x005E5F40 each test it for 2).
const CONTROLS_GROUP: i32 = 2;

/// The options' messages, and the Controls tab's remapping ones (core's `RemapMessage`, queued for [`key_remap`]). False
/// where the message is none of them.
pub fn message(message: &str, tree: &SharedTree) -> bool {
    if let Some(remap) = paragon_core::input::bindings::RemapMessage::parse(message) {
        tree.0.lock().unwrap().remap_messages.push(remap);
        return true;
    }
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    match name {
        "ClientOptions.SetClientOptionMessage" => {
            if let Some((option, value)) = args.split_once(' ') {
                tree.0.lock().unwrap().options.set(option, value);
            }
            true
        }
        "ClientOptions.CommitOptions" => {
            let mut t = tree.0.lock().unwrap();
            crate::ui::options::commit_options_message(&mut t.options);
            // `SaveToDragonAgeIni` saves each group (0x005E6B90), the Controls tab's with `SaveKeyBindings`.
            t.key_file_asks.push(paragon_core::gui::tree::KeyFileAsk::Save);
            true
        }
        "ClientOptions.RestoreDefaults" => {
            let group = args.trim().parse().unwrap_or(-1);
            let mut t = tree.0.lock().unwrap();
            t.options.restore(group);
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
    cx.tree.0.lock().unwrap().options.backup();
}

/// Every close (`Close` 0x0072EC00), however the screen went (its own Cancel and OK, where OK has committed and so changes nothing,
/// a hide, a Tab to another screen, a mode's pop): the backup put back. The values are read each frame (`apply`), so the revert
/// takes effect with the next. (The exe re-applies the controls, audio and video groups at the close; Paragon acts on the volumes
/// and the difficulty only.)
pub(crate) fn close(cx: &mut crate::ui::gui::dispatch::Cx) {
    let mut t = cx.tree.0.lock().unwrap();
    let changed = t.options.revert();
    // `RevertAll` (0x005E5F60) copies every group back (`CopyTabFrom` 0x005E49C0), the Controls tab's with
    // `LoadKeyBindings`: the keys as the file has them, so a remap not kept by OK is undone.
    t.key_file_asks.push(paragon_core::gui::tree::KeyFileAsk::Load);
    info!("gui: options closed, {changed} changed values put back");
}

/// What [`apply`] reads and changes of the app.
#[derive(bevy::ecs::system::SystemParam)]
pub struct ApplyFrame<'w, 's> {
    tree: Res<'w, SharedTree>,
    volumes: ResMut<'w, Volumes>,
    gamma: ResMut<'w, crate::render::display_gamma::GammaOption>,
    definitions: Res<'w, crate::world::level::MaterialDefinitions>,
    shadows: ResMut<'w, crate::render::shadow::Quality>,
    lights: Option<ResMut<'w, crate::world::level::lights::LevelLights>>,
    windows: Query<'w, 's, &'static mut Window, With<bevy::window::PrimaryWindow>>,
    monitors: Query<'w, 's, &'static bevy::window::Monitor, With<bevy::window::PrimaryMonitor>>,
    started: Local<'s, bool>,
}

/// What the options tell the rules ([`apply`]): the difficulty, an OK's OPTIONS_CHANGED, the gore and the loot's shimmer,
/// the creatures' show distance, and the options as last kept for the frame effects.
struct OptionsTold {
    difficulty: i32,
    options_changed: bool,
    show_gore: bool,
    loot_shimmer: bool,
    creature_show_distance: f32,
    saved: paragon_core::gui::panels::options::Options,
}

/// Reads the options at the start and hands what Paragon acts on to the game: the difficulty, the sound volumes. (The key
/// list is [`key_remap`]'s.) Exclusive: an OK's OPTIONS_CHANGED is queued on the module through the rules' world; the app's
/// side is changed first, then the rules told, each where it changed.
pub fn apply(world: &mut World, frame: &mut SystemState<ApplyFrame>) {
    if !rules::has_rules(world) {
        return;
    }
    let Ok(frame) = frame.get_mut(world) else {
        return;
    };
    let told = apply_options(frame);
    let state: &paragon_core::world::WorldState = rules::rules(world);
    if state.interface.game_difficulty != told.difficulty {
        rules::rules_mut(world).interface.game_difficulty = told.difficulty;
    }
    // An OK (or Alt+Enter) tells the module: `HandleMessage_CommitOptionsMessage` (0x005E6B60) queues it
    // OPTIONS_CHANGED after the save and the apply, where there is a module (the campaign's module script sets the
    // party's difficulty again on it). The commit holds the ask, since it has no world; the difficulty above is the
    // live one the script will read.
    if told.options_changed {
        paragon_core::gui::panels::options::raise_options_changed(rules::rules_mut(world));
    }
    // ShowGore (ClientOptions +0x88): off draws no blood and answers GetCreatureGoreLevel 0.0 (creature/gore.rs).
    if rules::rules(world).interface.show_gore != told.show_gore {
        rules::rules_mut(world).interface.show_gore = told.show_gore;
    }
    // LootShimmer (ClientOptions +0x1D8+0xC): off, a type 2 effect starts no visual (0x007A01CD).
    if rules::rules(world).interface.loot_shimmer != told.loot_shimmer {
        rules::rules_mut(world).interface.loot_shimmer = told.loot_shimmer;
    }
    // `g_creatureShowDistance`, written by `SetGraphicsDetailLevel` (0x00459042) for the level it applied (a new world, a
    // load, takes it again).
    if rules::rules(world).interface.creature_show_distance != told.creature_show_distance {
        rules::rules_mut(world).interface.creature_show_distance = told.creature_show_distance;
    }
    // The frame effects' switch, from a changed `EnableFrameBufferEffects` (`ApplyChangedOptions` 0x005E1A10 to 0x005E1A23),
    // and their level, from a changed `GraphicsDetailLevel` (0x005E1B77, `SetGraphicsDetailLevel`'s store at 0x00458ED3;
    // render/frame.rs).
    rules::with_rules_unmarked(world, |w| {
        crate::render::frame::apply_changed_options(&mut w.frame_effects, &told.saved);
    });
}

/// [`apply`]'s side of the app: the options read, the volumes, the gamma, the display, the shadows, the lights and the
/// materials' detail; what the rules are told is answered.
fn apply_options(frame: ApplyFrame) -> OptionsTold {
    let ApplyFrame {
        tree,
        mut volumes,
        mut gamma,
        definitions,
        mut shadows,
        lights,
        mut windows,
        monitors,
        mut started,
    } = frame;
    let mut t = tree.0.lock().unwrap();
    if !t.options.loaded() {
        t.options = crate::ui::options::load();
    }
    let window = t.resolution;
    t.options.set_window(window);
    let difficulty = t.options.difficulty();
    let options_changed = t.options.take_options_changed();
    let show_gore = t.options.get(&["GameOptions", "ShowGore"]).as_deref() != Some("0");
    let loot_shimmer = t.options.get(&["GameOptions", "LootShimmer"]).as_deref() != Some("0");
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
    // option compared with the saved one, then `SetGraphicsDetailLevel` 0x00458EB0 -> `MaterialManager::RebindMaterials`
    // 0x004F7BF0, which selects every material's technique again by the level). Paragon chooses at each `pass`, so a
    // material made from now on has the new level's; the meshes already made keep their own until the area is loaded
    // again (the exe's `MaterialObjectManager::ReloadAll` 0x004F6F60 swaps them in place: not ported, #386).
    // The texture quality (`ApplyChangedOptions` -> `SwitchTextureQuality` 0x005FBD50, which drops each package's texture
    // folder of the old quality and adds the new one's, then the live textures are reloaded). PARTIAL: the mips dropped
    // (`mip_skip`) follow at once, for every picture decoded from now on; the index's folder sources are built once (core's
    // install::Options::textures), so the new folder's files are read after a restart.
    // The video options below are the ones only an OK applies (`ApplyChangedOptions` from the commit, 0x005E6B90; a value
    // set on the screen applies the audio options only, 0x005DE283): read from the options as last kept, not the live ones.
    let saved = t.options.saved();
    if let Some(quality) = apply_changed_texture_pack(&saved) {
        info!("texture quality {quality}: mips follow now, the texture folder at the next start");
    }
    // The display: the start's mode (`EclipseGame::InitializeGraphics` 0x0040E4F0 creates the device full screen where
    // FullScreen says so; the window itself is made windowed at the size, main.rs), then what an OK or Alt+Enter asked of it
    // (`ApplyChangedOptions` 0x005E1370, core's `Options::changed_display`).
    // The start waits for the window and its display to be known (winit lists the displays as it starts).
    if let Ok(mut primary) = windows.single_mut()
        && let Ok(monitor) = monitors.single()
    {
        let change = if *started {
            t.options.take_display_change()
        } else {
            *started = true;
            let mode = t.options.display_mode();
            // The size is the window's as made (PARAGON_SIZE's where given, as the exe's command-line size at +0x210 and
            // +0x214 takes the place of the options', 0x0040E5B7 to 0x0040E5CF).
            (!mode.windowed).then_some(DisplayChange::Mode(DisplayMode {
                width: primary.resolution.physical_width(),
                height: primary.resolution.physical_height(),
                ..mode
            }))
        };
        if let Some(change) = change {
            apply_display_change(&mut primary, change, t.options.vsync(), Some(monitor));
        }
    }
    // The sun's shadow maps' flag and level, from the changed options (`ApplyChangedOptions` 0x005E1370: `EnableShadows` ->
    // `ShadowMaps::SetEnabled` 0x00451800, then the level -> `SetGraphicsDetailLevel` 0x00458EB0).
    let mut next = *shadows;
    next.0.apply_changed_options(&saved);
    if next != *shadows {
        *shadows = next;
    }
    // `g_creatureShowDistance`, written by `SetGraphicsDetailLevel` (0x00459042) for the level it applied (a new world, a
    // load, takes it again).
    let creature_show_distance = paragon_core::world::objects::scene::creature_show_distance(shadows.0.detail());
    let detail = crate::render::shadow::detail_of(&saved);
    // The light lists' limits, set again by the level (`SetGraphicsDetailLevel` 0x00458EB0 calls the graphics' slot +0x14
    // at 0x00458FF4, `ApplyLightQuality` 0x00528450 -> `ApplySceneLightQuality` 0x005272F0 -> `ApplyQuality` 0x00462210).
    // A figure's choice and an effect's light follow with the next frame; a level mesh keeps the lamps it was given at
    // the load (world/level/lights.rs `level_choice`, chosen once) until the area is loaded again.
    if let Some(mut lights) = lights
        && lights.scene.manager.graphics_detail() != detail
    {
        lights.scene.manager.set_graphics_detail(detail);
    }
    if definitions.0.detail() != detail {
        definitions.0.set_detail(detail);
        info!("graphics detail {detail}: techniques chosen again");
    }
    OptionsTold {
        difficulty,
        options_changed,
        show_gore,
        loot_shimmer,
        creature_show_distance,
        saved,
    }
}

/// What the display is asked to do, on the primary window:
///
/// - The device's reset (`ResetDevice` 0x00865B40, where both cases end) takes the vsync from the options each time it
///   runs (`g_useVSync`, PresentationInterval DEFAULT or IMMEDIATE, 0x00865B83: Fifo or AutoNoVsync).
/// - `D3DGraphicsDriver::SetDisplayMode` (0x0086ADF0), windowed: the back buffer the options' size, at least 200 by 200
///   (`ResetDevice` 0x00865BBA, 0x00865BC2), the window resized to it and centred on the desktop (`SetWindowPos`).
/// - Full screen: the device made exclusive at the display mode `FindClosestDisplayResolution` (0x00866250) picks from
///   the primary display's list (core's `full_screen_mode`; the default adapter is the primary display). With no mode of
///   the format listed, the window is left as it is (the request handed back).
fn apply_display_change(
    window: &mut Window,
    change: DisplayChange,
    vsync: bool,
    monitor: Option<&bevy::window::Monitor>,
) {
    use bevy::window::{MonitorSelection, VideoMode, VideoModeSelection, WindowMode, WindowPosition};
    /// The least back buffer side a windowed reset keeps (the 200 compared at 0x00865BBA and 0x00865BC2).
    const LEAST_WINDOWED_SIDE: u32 = 200;
    window.present_mode = if vsync {
        bevy::window::PresentMode::Fifo
    } else {
        bevy::window::PresentMode::AutoNoVsync
    };
    let DisplayChange::Mode(mode) = change else {
        return;
    };
    if mode.windowed {
        window.mode = WindowMode::Windowed;
        window.resolution.set(
            mode.width.max(LEAST_WINDOWED_SIDE) as f32,
            mode.height.max(LEAST_WINDOWED_SIDE) as f32,
        );
        window.position = WindowPosition::Centered(MonitorSelection::Primary);
        return;
    }
    let listed: Vec<ListedMode> = monitor
        .map(|m| {
            m.video_modes
                .iter()
                .map(|v| ListedMode {
                    width: v.physical_size.x,
                    height: v.physical_size.y,
                    bits: v.bit_depth,
                    refresh_millihertz: v.refresh_rate_millihertz,
                })
                .collect()
        })
        .unwrap_or_default();
    let desktop_refresh = monitor.and_then(|m| m.refresh_rate_millihertz);
    match full_screen_mode(&listed, (mode.width, mode.height), desktop_refresh) {
        Some(m) => {
            info!(
                "display: full screen {}x{} at {} mHz",
                m.width, m.height, m.refresh_millihertz
            );
            window.mode = WindowMode::Fullscreen(
                MonitorSelection::Primary,
                VideoModeSelection::Specific(VideoMode {
                    physical_size: UVec2::new(m.width, m.height),
                    bit_depth: m.bits,
                    refresh_rate_millihertz: m.refresh_millihertz,
                }),
            );
        }
        None => warn!(
            "display: no full-screen mode of the format near {}x{}; the window kept",
            mode.width, mode.height
        ),
    }
}

/// Alt+Enter (`Eclipse::PlatformWin32::OnWindowMessage` 0x00414970: WM_SYSKEYUP of VK_RETURN, 0x00414E76, which Windows
/// sends for a key let go while Alt is held): Full Screen turned over and the options committed as OK commits them
/// (core's `Options::toggle_full_screen`, then `CommitOptionsMessage` sent at once, 0x00414ECD).
pub fn alt_enter(keys: Res<ButtonInput<KeyCode>>, tree: Res<SharedTree>) {
    if alt_enter_released(&keys) {
        let mut t = tree.0.lock().unwrap();
        t.options.toggle_full_screen();
        info!(
            "Alt+Enter: full screen {}",
            t.options.number("VideoOptions.FullScreen") != 0.0
        );
        crate::ui::options::commit_options_message(&mut t.options);
    }
}

/// WM_SYSKEYUP of VK_RETURN (0x00414E76): Enter let go this frame with either Alt held.
fn alt_enter_released(keys: &ButtonInput<KeyCode>) -> bool {
    keys.just_released(KeyCode::Enter) && keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight])
}

/// Part of `CClientOptions::ApplyChangedOptions` (0x005E1370): a changed `VideoOptions.TexturePack` (0x005E1CBC, `JZ` over the
/// call when unchanged) gives `SetTextureQuality` (0x00459060, 0x005E1CCE) the option at +0x4A0 as read, unclamped
/// (`Options::texture_quality`, as the start-up's). The quality set holds the option last applied (nothing else sets it
/// after the start-up), so the option differing from it is the option changed. Answers the quality set where it changed.
pub fn apply_changed_texture_pack(options: &paragon_core::gui::panels::options::Options) -> Option<i32> {
    let quality = options.texture_quality();
    if daolib_sys::texture_quality() == quality {
        return None;
    }
    daolib_sys::set_texture_quality(quality);
    Some(quality)
}

/// The Controls tab's side of the keys (`GroupedInputMappings`, the data tree's `InputMappings`): the movie's remapping
/// messages handed to the input's remap (core's `Remapping::handle`), what the Options screen asked of `KeyBindings.ini`
/// done in order (OK's save, every close's read, Restore Defaults' reset), and the tree's key list written from the keys
/// and the remap as they now are: each action's keys as text (`InputWord::ToDisplayText` 0x00881090 over the key records
/// `BuildKeyNames` 0x00882680 reads from the install, written again when the keys, `SwapMouseButtons` or the talk table
/// change), its description (the talk table's text of `AddAction`'s string), its two remapping flags and the last report
/// (`RemappingError`).
pub fn key_remap(
    tree: Res<SharedTree>,
    install: Res<crate::world::level::Install>,
    talks: Option<Res<crate::conversation::dialogue::talks::Talks>>,
    mut keys: ResMut<crate::input::ActionKeys>,
    mut remap: ResMut<crate::input::bindings::KeyRemap>,
    mut records: Local<Option<paragon_core::input::tables::KeyRecords>>,
    mut shown: Local<Option<(bool, bool)>>,
) {
    use paragon_core::gui::tree::KeyFileAsk;
    use paragon_core::input::tables::Action;
    let mut t = tree.0.lock().unwrap();
    for message in std::mem::take(&mut t.remap_messages) {
        remap.handle(message);
    }
    for ask in std::mem::take(&mut t.key_file_asks) {
        match ask {
            KeyFileAsk::Save => keys.save_key_bindings(),
            KeyFileAsk::Load => keys.load_key_bindings(),
            KeyFileAsk::Reset => keys.reset(crate::input::bindings::keymap_rows(&install.0)),
        }
    }
    let talk = |id: u32| talks.as_ref().and_then(|talks| talks.string(id));
    let string = |id: u32| talk(id).unwrap_or_default();
    if t.key_descriptions.is_empty() && talks.is_some() {
        t.key_descriptions = Action::ALL
            .into_iter()
            .map(|a| (a.name().to_owned(), a.description().map(string).unwrap_or_default()))
            .collect();
    }
    let records = &*records.get_or_insert_with(|| key_records(&install.0));
    // `ToDisplayText` reads the option as it is when it runs (0x00881127).
    let swapped = t.options.number("ControlOptions.SwapMouseButtons") != 0.0;
    let now = (swapped, talks.is_some());
    if keys.is_changed() || t.keys.is_empty() || *shown != Some(now) {
        *shown = Some(now);
        t.keys = Action::ALL
            .into_iter()
            .map(|a| {
                let text = |slot| keys.get(a, slot).display_text(records, swapped, talk);
                (a.name().to_owned(), [text(0), text(1)])
            })
            .collect();
    }
    if remap.is_changed() {
        t.remapping = remap.0.clone();
        t.remapping_error = remap.error.map(|r| r.text(string)).unwrap_or_default();
    }
}

/// The key records `BuildKeyNames` (0x00882680) makes: each named key's display name, the string id in its row of the
/// install's inputmap table (`InputMappings`, worksheet 0x10B); a string id below 0 is none, as the talk table has no
/// string for it.
fn key_records(install: &daolib_sys::Index) -> paragon_core::input::tables::KeyRecords {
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
    use paragon_core::gui::panels::options::Options;

    /// OnWindowMessage 0x00414970: Alt+Enter is WM_SYSKEYUP of VK_RETURN (0x00414E76), Enter let go with an Alt held (either
    /// one); Enter alone, Alt alone, or Enter let go after Alt are not it.
    #[test]
    fn on_window_message_0x00414970_alt_enter_is_enter_let_go_with_alt_held() {
        for alt in [KeyCode::AltLeft, KeyCode::AltRight] {
            let mut keys = ButtonInput::<KeyCode>::default();
            keys.press(alt);
            keys.press(KeyCode::Enter);
            keys.clear();
            keys.release(KeyCode::Enter);
            assert!(alt_enter_released(&keys), "{alt:?}");
        }
        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::Enter);
        keys.clear();
        keys.release(KeyCode::Enter);
        assert!(!alt_enter_released(&keys), "Enter alone");
        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::AltLeft);
        assert!(!alt_enter_released(&keys), "Alt alone");
        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::AltLeft);
        keys.press(KeyCode::Enter);
        keys.clear();
        keys.release(KeyCode::AltLeft);
        keys.release(KeyCode::Enter);
        assert!(!alt_enter_released(&keys), "Alt let go first");
    }

    fn texture_pack(value: &str) -> Options {
        Options::from_texts(Some(&format!("[VideoOptions]\nTexturePack={value}\n")), None)
    }

    /// CClientOptions::ApplyChangedOptions 0x005E1370: a changed TexturePack hands SetTextureQuality 0x00459060 the option as
    /// read (0x005E1CC8 reads +0x4A0, 0x005E1CCE calls it, nothing clamps between), and an unchanged one calls nothing
    /// (0x005E1CBC). One test, as the quality is the process's.
    #[test]
    fn client_options_apply_changed_options_0x005e1370_hands_a_changed_texture_pack_to_set_texture_quality() {
        daolib_sys::set_texture_quality(2);
        assert_eq!(apply_changed_texture_pack(&texture_pack("0")), Some(0));
        assert_eq!(daolib_sys::texture_quality(), 0);
        assert_eq!(
            apply_changed_texture_pack(&texture_pack("0")),
            None,
            "unchanged: no call"
        );
        assert_eq!(daolib_sys::texture_quality(), 0);
        assert_eq!(apply_changed_texture_pack(&texture_pack("1")), Some(1));
        assert_eq!(
            apply_changed_texture_pack(&texture_pack("3")),
            Some(3),
            "the option as read, not clamped"
        );
        assert_eq!(daolib_sys::texture_quality(), 3);
        daolib_sys::set_texture_quality(2);
    }
}
