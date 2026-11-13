//! The Options screen (issue #19): the game's own `optionsmenu` movie over the options (options.rs, which says where the values
//! are from and what takes effect).

use crate::audio::mixer::Volumes;
use crate::ui::gui::SharedTree;
use bevy::prelude::*;

/// The options' messages. False where the message is not one.
pub fn message(message: &str, tree: &SharedTree) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    match name {
        "ClientOptions.SetClientOptionMessage" => {
            if let Some((option, value)) = args.split_once(' ') {
                tree.0.lock().unwrap().options.set(option, value);
            }
            true
        }
        "ClientOptions.CommitOptions" => {
            crate::ui::options::commit(&mut tree.0.lock().unwrap().options);
            true
        }
        "ClientOptions.RestoreDefaults" => {
            let group = args.trim().parse().unwrap_or(-1);
            tree.0.lock().unwrap().options.restore(group);
            true
        }
        _ => false,
    }
}

/// The screen's show (`GUIOptions::OnShow` 0x0072EBE0): the live values taken as the backup that a close puts back.
pub(crate) fn show(cx: &mut crate::ui::gui::Cx) {
    cx.tree.0.lock().unwrap().options.backup();
}

/// Every close (`Close` 0x0072EC00), however the screen went (its own Cancel and OK, where OK has committed and so changes nothing,
/// a hide, a Tab to another screen, a mode's pop): the backup put back. The values are read each frame (`apply`), so the revert
/// takes effect with the next. (The exe re-applies the controls, audio and video groups at the close; Paragon acts on the volumes
/// and the difficulty only.)
pub(crate) fn close(cx: &mut crate::ui::gui::Cx) {
    let changed = cx.tree.0.lock().unwrap().options.revert();
    info!("gui: options closed, {changed} changed values put back");
}

/// Reads the options at the start and hands what Paragon acts on to the game: the difficulty, the sound volumes.
pub fn apply(
    tree: Res<SharedTree>,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<crate::scripting::ScriptWorld>,
    mut volumes: ResMut<Volumes>,
    mut gamma: ResMut<crate::render::display_gamma::GammaOption>,
    definitions: Res<crate::world::level::MaterialDefinitions>,
    mut shadows: ResMut<crate::render::shadow::Quality>,
    frame_effects: Option<ResMut<crate::render::frame::FrameEffects>>,
    mut windows: Query<&mut Window, With<bevy::window::PrimaryWindow>>,
    mut presented: Local<Option<(bool, (u32, u32))>>,
) {
    let mut t = tree.0.lock().unwrap();
    if !t.options.loaded() {
        t.options = crate::ui::options::load();
    }
    if t.keys.is_empty() {
        t.keys = default_keys(&install.0);
    }
    let window = t.resolution;
    t.options.set_window(window);
    let difficulty = t.options.difficulty();
    if world.0.interface.game_difficulty != difficulty {
        world.0.interface.game_difficulty = difficulty;
    }
    // ShowGore (ClientOptions +0x88): off draws no blood and answers GetCreatureGoreLevel 0.0 (creature/gore.rs).
    let show_gore = t.options.get(&["GameOptions", "ShowGore"]).as_deref() != Some("0");
    if world.0.interface.show_gore != show_gore {
        world.0.interface.show_gore = show_gore;
    }
    // LootShimmer (ClientOptions +0x1D8+0xC): off, a type 2 effect starts no visual (0x007A01CD).
    let loot_shimmer = t.options.get(&["GameOptions", "LootShimmer"]).as_deref() != Some("0");
    if world.0.interface.loot_shimmer != loot_shimmer {
        world.0.interface.loot_shimmer = loot_shimmer;
    }
    let want = Volumes::from_options(&t.options);
    if *volumes != want {
        *volumes = want;
    }
    t.subtitles = t.options.subtitles();
    // The Gamma option, applied to the whole picture (0x00412F1B, render/display_gamma.rs).
    let want = crate::render::display_gamma::GammaOption(crate::render::display_gamma::gamma_of_slider(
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
    if let Some(quality) = apply_changed_texture_pack(&t.options) {
        info!("texture quality {quality}: mips follow now, the texture folder at the next start");
    }
    // The device's reset (`ResetDevice` 0x00865B40) takes the vsync and the window's size from the options again each time it
    // runs, which the options' apply does (`ApplyVideoSelections` 0x005DEE10): PresentationInterval DEFAULT or IMMEDIATE
    // (0x00865B83, Fifo or AutoNoVsync) and, windowed, the window resized to the back buffer (at least 200 by 200,
    // 0x00865BBA, 0x00865BC2; SetWindowPos 0x00865E28). The start-up's own are the window's creation (main.rs).
    let wanted = (t.options.vsync(), t.options.resolution());
    match *presented {
        None => *presented = Some(wanted),
        Some(was) if was != wanted => {
            *presented = Some(wanted);
            if let Ok(mut window) = windows.single_mut() {
                window.present_mode = if wanted.0 {
                    bevy::window::PresentMode::Fifo
                } else {
                    bevy::window::PresentMode::AutoNoVsync
                };
                window.resolution.set(wanted.1.0 as f32, wanted.1.1 as f32);
            }
        }
        Some(_) => {}
    }
    // The sun's shadow maps' flag and level, from the changed options (`ApplyChangedOptions` 0x005E1370: `EnableShadows` ->
    // `ShadowMaps::SetEnabled` 0x00451800, then the level -> `SetGraphicsDetailLevel` 0x00458EB0).
    let mut next = *shadows;
    next.0.apply_changed_options(&t.options);
    if next != *shadows {
        *shadows = next;
    }
    // The frame effects' switch, from a changed `EnableFrameBufferEffects` (`ApplyChangedOptions` 0x005E1A10 to 0x005E1A23),
    // and their level, from a changed `GraphicsDetailLevel` (0x005E1B77, `SetGraphicsDetailLevel`'s store at 0x00458ED3;
    // render/frame.rs).
    if let Some(mut effects) = frame_effects
        && effects.bypass_change_detection().apply_changed_options(&t.options)
    {
        effects.set_changed();
    }
    let detail = crate::render::shadow::detail_of(&t.options);
    if definitions.0.detail() != detail {
        definitions.0.set_detail(detail);
        info!("graphics detail {detail}: techniques chosen again");
    }
}

/// Part of `CClientOptions::ApplyChangedOptions` (0x005E1370): a changed `VideoOptions.TexturePack` (0x005E1CBC, `JZ` over the
/// call when unchanged) gives `SetTextureQuality` (0x00459060, 0x005E1CCE) the option at +0x4A0 as read, unclamped
/// (`Options::texture_quality`, as the start-up's). The quality set holds the option last applied (nothing else sets it
/// after the start-up), so the option differing from it is the option changed. Answers the quality set where it changed.
pub fn apply_changed_texture_pack(options: &crate::ui::options::Options) -> Option<i32> {
    let quality = options.texture_quality();
    if daolib_sys::texture_quality() == quality {
        return None;
    }
    daolib_sys::set_texture_quality(quality);
    Some(quality)
}

/// The keys the game starts with, by action: keymap.gda (table 292), whose rows are `<Action>_0` and `_1` and whose en-us column
/// is the key as an ini name.
fn default_keys(install: &daolib_sys::Index) -> std::collections::HashMap<String, [String; 2]> {
    let mut keys: std::collections::HashMap<String, [String; 2]> = std::collections::HashMap::new();
    for row in install.worksheet_rows(292).unwrap_or_default() {
        let text = |column: &str| {
            install
                .worksheet_cell(292, row, column)
                .ok()
                .and_then(|c| c.text().map(str::to_owned))
                .unwrap_or_default()
        };
        let label = text("Label");
        if let Some((action, slot)) = label.rsplit_once('_')
            && let Ok(slot) = slot.parse::<usize>()
            && slot < 2
        {
            keys.entry(action.to_owned()).or_default()[slot] = crate::ui::tree::key_text(&text("en-us"));
        }
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::options::Options;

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
