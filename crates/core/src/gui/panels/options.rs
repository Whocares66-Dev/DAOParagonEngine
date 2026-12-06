//! The game's options (issue #19): the values, their start values, the lists the screen offers and what the movie reads and sets.
//! Moved from the app's ui/options.rs (#392), which reads and writes the files; its head says where the values come from.

use crate::scripting::events::{EventData, Queued};
use crate::world::World;
use std::collections::BTreeMap;

/// The values of every option as `Section.Key`.
pub type Values = BTreeMap<String, String>;

/// Values Paragon keeps in its own file beside the options the screen shows: the training modes seen (`ClientOptions` +0x1C8, a
/// bit word `SetTrainingMode` 0x00692E90 adds to), which the game saves into DragonAge.ini and Paragon, which never writes
/// that file, keeps here; `[Movies] FirstRun` (`ClientOptions` +0x540), which `GameModePregame::Enter` (0x0064CB50, at 0x0064CCE2) clears and
/// saves (`SaveToDragonAgeIni`); and the two languages, `Locale` (+0x118) and `VOLanguage` (+0x140), which
/// `EclipseGame::SetUpFileAliases` (0x0040F000) settles and saves ([`Options::settle_languages`]).
pub const KEPT_EXTRA: &[&str] = &["GameOptions.CompletedTraining", "Movies.FirstRun", LOCALE, VO_LANGUAGE];

/// The text's language (`ClientOptions` +0x118, the option named `Locale` by `CClientOptions::CClientOptions` 0x005E7DD0,
/// which starts it empty: the constant 0x00ADEF14 assigned at 0x005E9256).
pub const LOCALE: &str = "GameOptions.Locale";

/// The voice's language (`ClientOptions` +0x140, the option named `VOLanguage` by the constructor, which starts it empty).
pub const VO_LANGUAGE: &str = "GameOptions.VOLanguage";

/// The subtitles' option (`ClientOptions` +0x78, named `SubtitlesLevel` by the constructor).
const SUBTITLES_LEVEL: &str = "GameOptions.SubtitlesLevel";

/// The subtitles' level `SetUpFileAliases` sets when the two languages started unset and settle apart (`PUSH 0x1` at
/// 0x0040F96F, given to the option's setter, its vtable +0x54).
const SUBTITLES_FOR_ANOTHER_VOICE: &str = "1";

/// The options the game keeps, with the values it starts with, by tab group (the movie's: Game 0, Online 1, Controls 2,
/// Audio 3, Video 4): what an option holds where the file lacks its key, and what Restore Defaults gives its tab. The
/// values are the ones `CClientOptions::CClientOptions` (0x005E7DD0) registers each option with, but the Online tab's,
/// which Paragon starts off on purpose (the constructor starts most of them on: Paragon has no online service to send
/// to), and `RevealPlotHelp`, which the constructor does not register.
pub const DEFAULTS: &[(i32, &str, &str)] = &[
    (0, "GameOptions.DifficultyLevel", "1"),
    (0, "GameOptions.PlotAssist", "1"),
    (0, SUBTITLES_LEVEL, "0"),
    (0, "GameOptions.ShowGore", "1"),
    (0, "GameOptions.ShowTutorials", "1"),
    (0, "GameOptions.AutoPauseCombat", "0"),
    (0, "GameOptions.AutoSave", "1"),
    (0, "GameOptions.LootShimmer", "1"),
    (0, "GameOptions.ShowPartyDamageNumbers", "1"),
    (0, "GameOptions.ShowHostileDamageNumbers", "1"),
    (0, "GameOptions.ShowSpecialMoveFloaties", "1"),
    (0, "GameOptions.RevealPlotHelp", "0"),
    (1, "OnlineOptions.EnableOnlineTelemetry", "0"),
    (1, "OnlineOptions.AutoDownloadOldEntitlements", "0"),
    (1, "OnlineOptions.AutoScreenshots", "0"),
    (1, "OnlineOptions.AutoScreenshotsNotification", "0"),
    (1, "OnlineOptions.AutoUploadScreenshot", "0"),
    (1, "OnlineOptions.AutoUploadProfile", "0"),
    (2, "ControlOptions.MouseSensitivity", "1"),
    (2, "ControlOptions.MouseZoomSensitivity", "2"),
    (2, "ControlOptions.InvertXAxis", "0"),
    (2, "ControlOptions.InvertYAxis", "0"),
    (2, "ControlOptions.SwapMouseButtons", "0"),
    (3, "AudioOptions.SFXDisabled", "0"),
    (3, "AudioOptions.MusicDisabled", "0"),
    (3, "AudioOptions.DialogDisabled", "0"),
    (3, "AudioOptions.UseStereoSound", "0"),
    (3, "AudioOptions.SoundFXVolume", "10"),
    (3, "AudioOptions.DialogVolume", "10"),
    (3, "AudioOptions.MusicVolume", "10"),
    (4, "VideoOptions.ResolutionWidth", "1024"),
    (4, "VideoOptions.ResolutionHeight", "768"),
    (4, "VideoOptions.FullScreen", "1"),
    // The constructor's false (`RegisterOption(.., useVSync, false, "UseVSync")`).
    (4, "VideoOptions.UseVSync", "0"),
    (4, "VideoOptions.Gamma", "0.5"),
    // The constructor's 1 (stored at 0x005EBA5D).
    (4, "VideoOptions.TexturePack", "1"),
    // The constructor's 3 (`CClientOptions::CClientOptions` 0x005E7DD0 stores it into +0x4F0 at 0x005EBE00; #438).
    (4, "VideoOptions.GraphicsDetailLevel", "3"),
    (4, "VideoOptions.AntialiasingLevel", "0"),
    (4, "VideoOptions.EnableFrameBufferEffects", "1"),
    (4, "VideoOptions.ForceLowSettings", "0"),
    (4, "VideoOptions.EnableShadows", "1"),
    (4, "VideoOptions.UseTrilinearFiltering", "0"),
    (4, "VideoOptions.AnisotropicFilteringLevel", "0"),
    (4, "VideoOptions.DisableMRT", "0"),
    (4, "VideoOptions.RefreshRate", "60"),
    (4, "VideoOptions.UseTripleBuffering", "0"),
    (4, "VideoOptions.UseDesktopGamma", "0"),
    (4, "VideoOptions.DisableAspectRatioCorrection", "0"),
    (3, "AudioOptions.SoundDisabled", "0"),
    (3, "AudioOptions.MusicSystemDisabled", "0"),
    (1, "OnlineOptions.EnableOnlineFeatures", "0"),
    (1, "OnlineOptions.AutoDownloadOffers", "0"),
];

/// The modes the resolution picker lists (a stand-in for the device's), and the anti-aliasing sample counts.
const RESOLUTIONS: [(u32, u32); 10] = [
    (800, 600),
    (1024, 768),
    (1280, 720),
    (1280, 1024),
    (1366, 768),
    (1600, 900),
    (1920, 1080),
    (1920, 1200),
    (2560, 1440),
    (3840, 2160),
];
const SAMPLES: [i32; 4] = [0, 2, 4, 8];

/// The movie's resolution choice, an index in the resolutions listed (`CClientOptions` +0x8C0, read by
/// `ApplyVideoSelections` 0x005DEE14).
pub const SCREEN_RES_INDEX: &str = "ScreenResIndex";

/// The movie's anti-aliasing choice, an index in the levels listed (`CClientOptions` +0x90C, read by
/// `ApplyVideoSelections` 0x005DEF4F).
pub const ANTIALIAS_INDEX: &str = "AntialiasIndex";

/// The options Paragon does not act on, with their label's and their tooltip's string in the talk table (the movie's
/// `Localization.Strings.LOC_*`, whose ids the movie asks `GetTlkString` for): the screen shows the game's value and the
/// option does nothing, and says so: a `*` after the label and a line in the tooltip ([`annotate`]). They are the stereo
/// switch (the mixer has no speaker mode) and the Online tab's. Every other option the screen shows is read somewhere:
/// the game tab's by the scripts' getters and the rules (the plot assist, the gore, the tutorials, the pause at a fight's
/// start, the autosave, the loot's shimmer, the floaties), the controls' by the camera and the clicks, and the video
/// tab's by the window and the renderer (the vsync and the gamma, the texture quality, the graphics detail, the frame
/// effects, the multisampling).
pub const NOT_USED: &[(&str, u32, u32)] = &[
    ("AudioOptions.UseStereoSound", 400511, 400512),
    ("OnlineOptions.EnableOnlineTelemetry", 376834, 395675),
    ("OnlineOptions.AutoDownloadOldEntitlements", 376837, 395680),
    ("OnlineOptions.AutoScreenshots", 377347, 395681),
    ("OnlineOptions.AutoScreenshotsNotification", 398680, 398681),
    ("OnlineOptions.AutoUploadScreenshot", 376838, 395682),
    ("OnlineOptions.AutoUploadProfile", 376840, 395684),
];

/// A string of the talk table as the options movie reads it: the label or tooltip of an option Paragon does not act on says so.
pub fn annotate(id: u32, text: String) -> String {
    if NOT_USED.iter().any(|(_, label, _)| *label == id) {
        format!("{text} *")
    } else if NOT_USED.iter().any(|(_, _, tooltip)| *tooltip == id) {
        format!(
            "{text}

* Paragon does not use this setting yet: it shows the game's value and changes nothing."
        )
    } else {
        text
    }
}

/// The game's options as the screen reads them.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// The game's own file (never written).
    game: Values,
    /// Now, and as last kept.
    values: Values,
    kept: Values,
    loaded: bool,
    /// The window's size, which the resolution list holds when the file does not.
    window: (u32, u32),
    /// The vsync as last applied (`g_useVSync` 0x00C1EB50): [`Options::vsync`].
    use_vsync: bool,
    /// The display change an OK asked for and the app has not yet applied ([`Options::take_display_change`]).
    display_change: Option<DisplayChange>,
    /// An OK was given and the module has not yet been told ([`Options::take_options_changed`]).
    options_changed: bool,
}

/// script.ldf's `EVENT_TYPE_OPTIONS_CHANGED`: `HandleMessage_CommitOptionsMessage` builds it with 0x60 (the store into
/// the event's type at 0x005E6BFE).
pub const OPTIONS_CHANGED: i32 = 96;

/// The module is told of an OK on the Options screen (`CClientOptions::HandleMessage_CommitOptionsMessage` 0x005E6B60,
/// after the save and `ApplyChangedOptions`): with a module (`GetModule` 0x005D4FC0, tested at 0x005E6BA2), an
/// OPTIONS_CHANGED event of the module's own making is queued to the module with no delay
/// (`AddEventDeltaTime(0, 0, module, module, 10, event)`, the call at 0x005E6C08), to be heard at the next drain: the
/// module's script takes the options the player kept from it (the campaign's sets the party's difficulty again). With no
/// module (the start menu's Options) nothing is queued.
pub fn raise_options_changed(world: &mut World) {
    let module = world.module();
    if world.get(module).is_none() {
        return;
    }
    let mut event = EventData::new(OPTIONS_CHANGED);
    event.creator = module;
    event.target = module;
    let at = world.world_ms();
    world.queue_delayed(Queued {
        at,
        event,
        script: None,
    });
}

/// The client options a script's getter or a rule reads at its call, each the engine's one options object's attribute
/// (`g_ClientOptions` 0x00C32938) as it is at that moment ([`Options::script_read`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptRead {
    /// `GetGraphicsDetailLevel` (0x00654CE0) and the corpse limit (`GetCorpseLimit` 0x007C4BD0): GraphicsDetailLevel.
    pub graphics_detail_level: i32,
    /// `GetAutoPauseCombatStatus` (0x0065E520): AutoPauseCombat (+0xB8, `ADD ECX, 0xB8` at 0x0065E526).
    pub auto_pause_combat: bool,
    /// `GetShowSpecialMoveFloaties` (0x00666340): ShowSpecialMoveFloaties (+0xF8).
    pub show_special_move_floaties: bool,
    /// `GetGamePlotAssist` (0x00666B10): PlotAssist (+0xA8).
    pub plot_assist: i32,
}

/// The options whose change `ApplyChangedOptions` (0x005E1370) answers with `SetDisplayMode`, in the order it compares
/// them (0x005E1CF0, 0x005E1DE6, 0x005E1EE0).
const DISPLAY_MODE_OPTIONS: [&str; 3] = [
    "VideoOptions.ResolutionWidth",
    "VideoOptions.ResolutionHeight",
    "VideoOptions.FullScreen",
];

/// The options whose change, the mode unchanged, `ApplyChangedOptions` answers with the device's reset (0x005E2165,
/// 0x005E2289; `g_graphics` slot 0xE0 at 0x005E2591).
const DEVICE_RESET_OPTIONS: [&str; 2] = ["VideoOptions.AntialiasingLevel", "VideoOptions.UseVSync"];

/// An option's text in a set of values: the set's, else the start value.
fn option_text<'a>(values: &'a Values, option: &str) -> Option<&'a str> {
    values
        .get(option)
        .map(String::as_str)
        .or_else(|| DEFAULTS.iter().find(|d| d.1 == option).map(|d| d.2))
}

/// The mode the device is given (`EclipseGame::SetDisplayMode` 0x004027E0, `D3DGraphicsDriver::SetDisplayMode`
/// 0x0086ADF0): the back buffer's size and whether it is windowed (the driver's +0x130, stored at 0x0086AE09, and the
/// request's `pp.Windowed`, +0x30, at 0x0086AE42).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayMode {
    pub width: u32,
    pub height: u32,
    pub windowed: bool,
}

/// What an OK asks of the display (`ApplyChangedOptions` 0x005E1370, [`Options::changed_display`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayChange {
    /// `SetDisplayMode` with the options' mode.
    Mode(DisplayMode),
    /// The device reset as it is (`g_graphics` slot 0xE0): the vsync and the multisampling taken again.
    Reset,
}

/// A full-screen mode a display lists: its size, bits per pixel and refresh rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListedMode {
    pub width: u32,
    pub height: u32,
    pub bits: u16,
    pub refresh_millihertz: u32,
}

/// The bits per pixel of the format the listed modes are matched against (`FindClosestDisplayResolution` 0x00866250, a
/// mode's +0xC with the request's +8, 0x008662E9): the creation parameters' format, A8R8G8B8 (0x15) where none is asked
/// (`ApplyCreationParameterDefaults` 0x00865420), 32 bits per pixel; the adapter's list holds the modes of X8R8G8B8 alone
/// (`CD3DEnumeration::EnumerateAdapters` 0x0086DC80), 32 bits per pixel too. The display's mode list (winit's) gives a
/// mode's format as its bits per pixel.
const FULL_SCREEN_BITS: u16 = 32;

/// The least width and height of a mode the adapter's list keeps: `CD3DEnumeration::CD3DEnumeration` (0x0086D630) sets
/// its minWidth 800 and minHeight 600, which `EnumerateAdapters` (0x0086DC80) holds each enumerated mode to (its
/// maximums and the refresh's bounds are the widest a value can be: no bound).
const LEAST_LISTED_SIZE: (u32, u32) = (800, 600);

/// The distance `FindClosestDisplayResolution` (0x00866250) starts from (0x0086627A): a mode farther than this is never
/// taken.
const CLOSEST_RESOLUTION_LIMIT: u64 = 100_000;

/// The adapter's mode list as `CD3DEnumeration::EnumerateAdapters` (0x0086DC80) keeps it from the display's: the modes of
/// the format ([`FULL_SCREEN_BITS`]) at least [`LEAST_LISTED_SIZE`], sorted (`std::sort` with `DisplayModeLess`, its
/// median at `std::_Med3` 0x0086BF10) wider first, then taller, then the higher format, then the higher refresh rate. The
/// searches below take the first of equals, so this order, not the display's, settles a tie.
fn adapter_modes(listed: &[ListedMode]) -> Vec<ListedMode> {
    let (least_width, least_height) = LEAST_LISTED_SIZE;
    let mut modes: Vec<ListedMode> = listed
        .iter()
        .copied()
        .filter(|m| m.bits == FULL_SCREEN_BITS && m.width >= least_width && m.height >= least_height)
        .collect();
    modes.sort_by_key(|m| std::cmp::Reverse((m.width, m.height, m.refresh_millihertz)));
    modes
}

/// The full-screen mode the device is made or changed at (`AcquireGraphicsDriver` 0x00865860 at the start,
/// `D3DGraphicsDriver::SetDisplayMode` 0x0086ADF0 after, both through `FitCreationParametersToMode` 0x00866E00), from the
/// adapter's list ([`adapter_modes`]):
///
/// - The size: `D3DGraphicsDriverManager::FindClosestDisplayResolution` (0x00866250): of the adapter's modes, the first
///   with the least |dw| + |dh| from the wanted size (a later one only where strictly nearer, under
///   [`CLOSEST_RESOLUTION_LIMIT`]; an exact size ends the search). None where the adapter lists no mode (the request
///   handed back, false).
/// - The refresh rate: `SetDisplayMode` zeroes its match options' refresh rate (+0x34, 0x0086AE57), as
///   `AcquireGraphicsDriver` does its own (the fourteenth, 0), so
///   `FitCreationParametersToMode` (0x00866E00) takes neither the request's rate (option 1, 0x00867520) nor the one nearest
///   it (option 2, 0x00867531) but starts from the desktop's (0x00867536: [ESP+0x68], the RefreshRate of the mode the
///   adapter's `GetAdapterDisplayMode`, the Direct3D object's slot +0x20, wrote at 0x00866E41) and takes, of the adapter's
///   modes of that size, the first with the least |refresh - desktop's|, an exact rate ending the search (0x008675CC
///   to 0x008675E7). The search starts from a distance of 100000 Hz (0x0086755B), which no two rates a display lists are
///   apart, so it is left out. With no desktop rate known (winit's `None`; the exe's 0 skips the search, 0x00867544), the
///   size's first in the adapter's list.
pub fn full_screen_mode(listed: &[ListedMode], want: (u32, u32), desktop_refresh: Option<u32>) -> Option<ListedMode> {
    let modes = adapter_modes(listed);
    let distance = |m: &ListedMode| u64::from(m.width.abs_diff(want.0)) + u64::from(m.height.abs_diff(want.1));
    let mut best: Option<(&ListedMode, u64)> = None;
    for mode in &modes {
        let d = distance(mode);
        if d < best.map_or(CLOSEST_RESOLUTION_LIMIT, |b| b.1) {
            best = Some((mode, d));
            if d == 0 {
                break;
            }
        }
    }
    let (first, _) = best?;
    let Some(desktop) = desktop_refresh.filter(|r| *r != 0) else {
        return Some(*first);
    };
    let at_size = |m: &&ListedMode| m.width == first.width && m.height == first.height;
    let mut nearest: Option<(&ListedMode, u32)> = None;
    for mode in modes.iter().filter(at_size) {
        let d = mode.refresh_millihertz.abs_diff(desktop);
        if nearest.is_none_or(|n| d < n.1) {
            nearest = Some((mode, d));
            if d == 0 {
                break;
            }
        }
    }
    Some(*nearest.map_or(first, |n| n.0))
}

/// An ini's `Section.Key` values.
pub fn parse(text: &str) -> Values {
    let mut out = Values::new();
    let mut section = String::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.to_owned();
        } else if let Some((k, v)) = line.split_once('=')
            && !section.is_empty()
        {
            out.insert(format!("{section}.{}", k.trim()), v.trim().to_owned());
        }
    }
    out
}

/// The size ReadIniString (0x004E1BF0) gives `GetPrivateProfileStringW` for its buffer (PUSH 0x200 at 0x004E1C4D), in
/// UTF-16 units, the terminator included.
const PROFILE_BUFFER: usize = 0x200;

/// The lengths ReadIniString (0x004E1BF0) takes for a failed read, whatever the value: `GetPrivateProfileStringW`'s count
/// compared with 0xFF (0x004E1C66) and 0xFE (0x004E1C6E).
const NOT_READ_LENGTHS: [usize; 2] = [0xFF, 0xFE];

/// The value ReadIniString (0x004E1BF0) turns into the empty string (the string at 0x00BF4890, compared at 0x004E1C8B).
const UNASSIGNED: &str = "(UNASSIGNED)";

/// What `GetPrivateProfileStringW` hands back for a value (ReadIniString 0x004E1BF0 gives it a 0x200-unit buffer): a
/// value wholly inside one pair of single or double quotes loses them, and at most one unit fewer than the buffer is kept.
pub fn profile_value(raw: &str) -> String {
    let mut chars: Vec<char> = raw.chars().collect();
    if let [open @ ('"' | '\''), inner @ .., close] = chars.as_slice()
        && open == close
    {
        chars = inner.to_vec();
    }
    let mut units = 0;
    chars
        .into_iter()
        .take_while(|c| {
            units += c.len_utf16();
            units < PROFILE_BUFFER
        })
        .collect()
}

/// `ReadIniString` (0x004E1BF0): an ini value as an option reads it, none where the read fails. `GetPrivateProfileStringW`'s
/// value ([`profile_value`]) fails where its count is 0 (an empty value, as a missing one: the `SBB` at 0x004E1CA4), 0xFF
/// or 0xFE; `(UNASSIGNED)` is read as the empty string (0x004E1C94), and is read.
pub fn read_ini_string(raw: &str) -> Option<String> {
    let value = profile_value(raw);
    let units = value.encode_utf16().count();
    if units == 0 || NOT_READ_LENGTHS.contains(&units) {
        return None;
    }
    Some(if value == UNASSIGNED { String::new() } else { value })
}

/// `CClientOptions::LoadGroupFromIni` (0x005DE2B0), for each group in turn as `LoadFromDragonAgeIni` (0x005E6600) asks: each
/// option's `[Section] Key` of DragonAge.ini read by [`read_ini_string`], the first of a key in the file
/// (`GetPrivateProfileStringW`'s, section and key compared without case) under the option's own name. An option whose read
/// fails keeps its start value (the exe writes that value back into the file, 0x005DE50F; Paragon never writes the game's
/// file, so it is left out here).
pub fn load_group_from_ini(text: &str) -> Values {
    let names = || DEFAULTS.iter().map(|d| d.1).chain(KEPT_EXTRA.iter().copied());
    let mut out = Values::new();
    let mut seen = std::collections::HashSet::new();
    let mut section = String::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.trim().to_owned();
        } else if let Some((k, v)) = line.split_once('=')
            && !section.is_empty()
        {
            let key = format!("{section}.{}", k.trim());
            if !seen.insert(key.to_lowercase()) {
                continue;
            }
            if let Some(value) = read_ini_string(v.trim()) {
                let name = names()
                    .find(|n| n.eq_ignore_ascii_case(&key))
                    .map_or(key, str::to_owned);
                out.insert(name, value);
            }
        }
    }
    out
}

impl Options {
    /// The game's file and Paragon's kept changes over it, as the two files' texts (none for a file that is not there): the
    /// groups the exe reads one by one in `LoadGroupFromIni` (0x005DE2B0, [`load_group_from_ini`]).
    pub fn from_texts(game: Option<&str>, own: Option<&str>) -> Self {
        let game = game.map(load_group_from_ini).unwrap_or_default();
        let mut values = game.clone();
        if let Some(own) = own {
            values.extend(parse(own));
        }
        let mut options = Self {
            game,
            kept: values.clone(),
            values,
            loaded: true,
            window: (0, 0),
            use_vsync: false,
            display_change: None,
            options_changed: false,
        };
        // `LoadFromDragonAgeIni` sets the global from the option read (0x005E66A1).
        options.use_vsync = options.use_vsync_option();
        options
    }

    /// The UseVSync option as it is now (+0x450), which the load and the apply copy into the global.
    fn use_vsync_option(&self) -> bool {
        self.number("VideoOptions.UseVSync") != 0.0
    }

    /// The values are kept, and Paragon's file's text is what is to be written: the keys that differ from the game's.
    /// The save (`SaveToDragonAgeIni` 0x005E6280) first applies the screen's choices ([`Self::apply_video_selections`]).
    /// A save alone (the training modes', `SetTrainingMode` 0x00692E90) applies no changed option; OK is
    /// [`Self::commit_options_message`].
    pub fn commit(&mut self) -> String {
        self.apply_video_selections();
        let text = self.ini_text();
        self.kept = self.values.clone();
        text
    }

    /// The options as last kept (`g_ClientOptionsSaved`, which `CopyToSaved` 0x005E4880 fills at the screen's show and at
    /// an OK, 0x005E7422): what the engine runs on for the options only an OK applies. A value set on the screen
    /// (`HandleMessage_SetClientOptionMessage` 0x005DE180) changes the live option and applies the audio options only
    /// (`ApplyAudioOptions` 0x005DDA30, called at 0x005DE283); the video options reach the renderer through `ApplyChangedOptions` (0x005E1370) at
    /// OK, against this copy, so a renderer that reads them each frame reads them here.
    pub fn saved(&self) -> Options {
        Options {
            values: self.kept.clone(),
            ..self.clone()
        }
    }

    /// `CClientOptions::HandleMessage_CommitOptionsMessage` (0x005E6B60), the screen's OK and Alt+Enter's message: the save
    /// (`SaveToDragonAgeIni` 0x005E6280, called at 0x005E6B89, which applies the screen's choices), then
    /// `ApplyChangedOptions` (0x005E1370, called at 0x005E6B90) against the options as last kept, whose display part is
    /// [`Self::changed_display`] (the change it asks for is held for the app, [`Self::take_display_change`]), then
    /// `CopyToSaved(false)` (0x005E4880, called at 0x005E7422: the values kept). Paragon's file's text is answered.
    pub fn commit_options_message(&mut self) -> String {
        self.apply_video_selections();
        let text = self.ini_text();
        if let Some(change) = self.changed_display() {
            self.display_change = Some(change);
        }
        // The module's OPTIONS_CHANGED event (0x005E6B9A to 0x005E6C08), which needs the world: held for the app
        // ([`Self::take_options_changed`], [`raise_options_changed`]).
        self.options_changed = true;
        self.kept = self.values.clone();
        text
    }

    /// Whether an OK was given since this was last asked: the app then tells the module ([`raise_options_changed`]).
    pub fn take_options_changed(&mut self) -> bool {
        std::mem::take(&mut self.options_changed)
    }

    /// What a script's getter or a rule reads of the options at its call: the live values, not the kept ones. The four
    /// getters read the options object's attributes themselves (`g_ClientOptions`, [`ScriptRead`]), and
    /// `HandleMessage_SetClientOptionMessage` (0x005DE180) sets the attribute as the screen's control is moved
    /// (`SetFromText`, before any OK), so a script sees a change at once; a close without OK puts the kept value back
    /// into the same attribute ([`Self::revert`]), and the script then sees that. (The renderer's options are another
    /// matter: `ApplyChangedOptions` hands them over at OK, [`Self::saved`].)
    pub fn script_read(&self) -> ScriptRead {
        ScriptRead {
            graphics_detail_level: self.number("VideoOptions.GraphicsDetailLevel") as i32,
            auto_pause_combat: self.number("GameOptions.AutoPauseCombat") != 0.0,
            show_special_move_floaties: self.number("GameOptions.ShowSpecialMoveFloaties") != 0.0,
            plot_assist: self.number("GameOptions.PlotAssist") as i32,
        }
    }

    /// The display's part of `CClientOptions::ApplyChangedOptions` (0x005E1370), each option's text compared with the one
    /// kept (0x004C0E50 on the two attributes' slot +0x30 texts): ResolutionWidth (0x005E1E09), then ResolutionHeight
    /// (0x005E1F46), then FullScreen (0x005E206A), the first that differs giving `EclipseGame::SetDisplayMode`
    /// (0x004027E0) the options' width (+0x420), height (+0x430) and whether the mode is windowed (FullScreen +0x410 zero,
    /// `SETZ` at 0x005E223F), 0x005E2232 to 0x005E2262; with none of them changed, a changed AntialiasingLevel (0x005E239B)
    /// or UseVSync (0x005E24EE) resets the device (`g_graphics` slot 0xE0, 0x005E264D). Nothing changed asks for nothing.
    pub fn changed_display(&self) -> Option<DisplayChange> {
        let changed = |option: &str| option_text(&self.kept, option) != option_text(&self.values, option);
        if DISPLAY_MODE_OPTIONS.iter().any(|o| changed(o)) {
            Some(DisplayChange::Mode(self.display_mode()))
        } else if DEVICE_RESET_OPTIONS.iter().any(|o| changed(o)) {
            Some(DisplayChange::Reset)
        } else {
            None
        }
    }

    /// The mode `ApplyChangedOptions` (0x005E1370, 0x005E2232-0x005E2262) and the graphics' start
    /// (`EclipseGame::InitializeGraphics` 0x0040E4F0, 0x0040E588-0x0040E5B0) give the device: ResolutionWidth (+0x420) and ResolutionHeight (+0x430) as read
    /// (`SmartData::Attribute::Get`, a number of the text, 0 where it is none), windowed where FullScreen (+0x410) is 0.
    pub fn display_mode(&self) -> DisplayMode {
        let n = |k: &str| self.text(k).and_then(|t| t.trim().parse::<u32>().ok()).unwrap_or(0);
        DisplayMode {
            width: n("VideoOptions.ResolutionWidth"),
            height: n("VideoOptions.ResolutionHeight"),
            windowed: self.number("VideoOptions.FullScreen") == 0.0,
        }
    }

    /// The display change the last OK asked for, taken by the app to apply (`SetDisplayMode` or the device's reset).
    pub fn take_display_change(&mut self) -> Option<DisplayChange> {
        self.display_change.take()
    }

    /// Alt+Enter (`Eclipse::PlatformWin32::OnWindowMessage` 0x00414970, WM_SYSKEYUP with VK_RETURN, 0x00414E76): the
    /// FullScreen byte (+0x410) set to whether it was 0 (`SETZ` 0x00414E9E, slot +0x54 0x00414EA4), then a
    /// `CommitOptionsMessage` (vtable 0x00AE00EC) sent to the client options at once (`Messages::Send` 0x004D20C0), which
    /// is [`Self::commit_options_message`]: the caller sends it.
    pub fn toggle_full_screen(&mut self) {
        let full_screen = self.number("VideoOptions.FullScreen") != 0.0;
        self.set("VideoOptions.FullScreen", if full_screen { "0" } else { "1" });
    }

    /// The options' file text: the keys that differ from the game's.
    fn ini_text(&self) -> String {
        let mut text = String::new();
        let mut section = "";
        let mut keys: Vec<(&String, &String)> = self
            .values
            .iter()
            .filter(|(k, v)| {
                self.game.get(*k) != Some(*v)
                    && (DEFAULTS.iter().any(|d| d.1 == k.as_str()) || KEPT_EXTRA.contains(&k.as_str()))
            })
            .collect();
        keys.sort();
        for (k, v) in keys {
            let (s, name) = k.split_once('.').unwrap_or(("", k));
            if s != section {
                section = s;
                text.push_str(&format!("[{s}]\n"));
            }
            text.push_str(&format!("{name}={v}\n"));
        }
        text
    }

    pub fn loaded(&self) -> bool {
        self.loaded
    }

    /// The window's size, for the resolution the file does not give.
    pub fn set_window(&mut self, size: (u32, u32)) {
        self.window = size;
    }

    /// An option's text: the file's, else the start value.
    fn text(&self, option: &str) -> Option<&str> {
        self.values
            .get(option)
            .map(String::as_str)
            .or_else(|| DEFAULTS.iter().find(|d| d.1 == option).map(|d| d.2))
    }

    /// An option as a number (0 where it is none).
    pub fn number(&self, option: &str) -> f32 {
        self.text(option).and_then(|t| t.parse().ok()).unwrap_or(0.0)
    }

    /// The resolutions listed: the stand-ins and the current one.
    fn resolutions(&self) -> Vec<(u32, u32)> {
        let mut list = RESOLUTIONS.to_vec();
        let current = self.size();
        if !list.contains(&current) {
            list.push(current);
            list.sort_unstable();
        }
        list
    }

    /// The size the game makes its window's client area at start: `PlatformWin32` slot 3 (0x00416760) creates the window
    /// through 0x00413B10 (AdjustWindowRectEx over that client rect, centred on the desktop) at the client options' +0x420
    /// and +0x430 (`VideoOptions.ResolutionWidth`/`ResolutionHeight`, 1024 by 768 by default; DAOLib dev/GUI.md), and the
    /// device's windowed reset (0x00865B40) keeps it at least 200 by 200. The interface's movies are laid out against it
    /// (NoScale, 0x005111B0), so the window's size is what sets how large they look.
    pub fn resolution(&self) -> (u32, u32) {
        let n = |k: &str| {
            self.text(k)
                .and_then(|t| t.trim().parse::<u32>().ok())
                .unwrap_or(0)
                .max(200)
        };
        (n("VideoOptions.ResolutionWidth"), n("VideoOptions.ResolutionHeight"))
    }

    /// Whether the game waits for the display's refresh: `VideoOptions.UseVSync`, kept by `ApplyVideoSelections`
    /// (0x005DEE10, its last store, 0x005DF071) in 0x00C1EB50, which the device's reset (`ResetDevice` 0x00865B40,
    /// 0x00865B83) turns into the present parameters' PresentationInterval: DEFAULT (0, the display's refresh) when it is set,
    /// IMMEDIATE (0x80000000) when not. The option at CClientOptions+0x450 that store reads is UseVSync (its name, 0x005EB6B1;
    /// `LoadFromDragonAgeIni` also writes 0x00C1EB50, at 0x005E66A1, and the options' apply takes a changed UseVSync to the
    /// graphics' slot 0xE0). The RefreshRate and the triple
    /// buffering are the full-screen device's and not read here (a windowed device's refresh is the desktop's).
    /// The global is the option as last applied (the save's `ApplyVideoSelections` or the load): a change on the screen
    /// waits for OK, and neither a show nor a close sets it.
    pub fn vsync(&self) -> bool {
        self.use_vsync
    }

    /// `CClientOptions::ApplyVideoSelections` (0x005DEE10), the save's first act: the screen's choices made the options. The
    /// resolution chosen ([`SCREEN_RES_INDEX`], +0x8C0) becomes ResolutionWidth and ResolutionHeight (+0x420, +0x430) from
    /// the resolutions listed, and the anti-aliasing chosen ([`ANTIALIAS_INDEX`], +0x90C) AntialiasingLevel (+0x4D0); a
    /// choice below 0 or past its list's end changes nothing (the `JL` and `JGE` at 0x005DEE24/0x005DEE4C, 0x005DEF5E/
    /// 0x005DEF8D). The lists are built again from the options (`BuildResolutionChoices`), so a choice applied is spent. The
    /// refresh rate's and +0x92C's choices are the device's lists, which Paragon does not offer; the vsync's global is
    /// [`Self::vsync`].
    pub fn apply_video_selections(&mut self) {
        let chosen = |o: &Self, key: &str| {
            o.values
                .get(key)
                .and_then(|v| v.trim().parse::<i64>().ok())
                .and_then(|i| usize::try_from(i).ok())
        };
        if let Some((w, h)) = chosen(self, SCREEN_RES_INDEX).and_then(|i| self.resolutions().get(i).copied()) {
            self.values.insert("VideoOptions.ResolutionWidth".into(), w.to_string());
            self.values
                .insert("VideoOptions.ResolutionHeight".into(), h.to_string());
        }
        if let Some(s) = chosen(self, ANTIALIAS_INDEX).and_then(|i| self.samples().get(i).copied()) {
            self.values
                .insert("VideoOptions.AntialiasingLevel".into(), s.to_string());
        }
        self.build_resolution_choices();
        // The global from UseVSync, whatever the choices (0x005DF064-0x005DF071).
        self.use_vsync = self.use_vsync_option();
    }

    /// The texture quality the start-up gives `SetTextureQuality` (0x00459060): `VideoOptions.TexturePack`, the client
    /// option at +0x4A0, as read and unclamped (`EclipseGame::InitializeGraphics` 0x0040E4F0, 0x0040E601 to 0x0040E60D),
    /// unlike the graphics detail it clamps just before (core's `shadow_maps::graphics_detail_of`).
    pub fn texture_quality(&self) -> i32 {
        self.number("VideoOptions.TexturePack") as i32
    }

    /// The configured size (the file's, else the window's).
    fn size(&self) -> (u32, u32) {
        let n = |k: &str| self.values.get(k).and_then(|t| t.parse::<u32>().ok());
        match (n("VideoOptions.ResolutionWidth"), n("VideoOptions.ResolutionHeight")) {
            (Some(w), Some(h)) => (w, h),
            _ => self.window,
        }
    }

    /// The anti-aliasing levels listed: the stand-ins and the current one.
    fn samples(&self) -> Vec<i32> {
        let mut list = SAMPLES.to_vec();
        let current = self.number("VideoOptions.AntialiasingLevel") as i32;
        if !list.contains(&current) {
            list.push(current);
            list.sort_unstable();
        }
        list
    }

    /// `ClientOptions.<rest>` as the movie reads it.
    pub fn get(&self, rest: &[&str]) -> Option<String> {
        match rest {
            [SCREEN_RES_INDEX] => self.values.get(SCREEN_RES_INDEX).cloned().or_else(|| {
                self.resolutions()
                    .iter()
                    .position(|r| *r == self.size())
                    .map(|i| i.to_string())
            }),
            ["ScreenResList", n] => {
                let (w, h) = *self.resolutions().get(n.parse::<usize>().ok()?)?;
                Some(format!("{w} x {h}"))
            }
            [ANTIALIAS_INDEX] => self.values.get(ANTIALIAS_INDEX).cloned().or_else(|| {
                self.samples()
                    .iter()
                    .position(|s| *s == self.number("VideoOptions.AntialiasingLevel") as i32)
                    .map(|i| i.to_string())
            }),
            ["AntialiasList", n] => self.samples().get(n.parse::<usize>().ok()?).map(i32::to_string),
            [section, key] => self.text(&format!("{section}.{key}")).map(str::to_owned),
            _ => None,
        }
    }

    /// The size of a list the movie counts.
    pub fn count(&self, list: &str) -> Option<usize> {
        match list {
            "ScreenResList" => Some(self.resolutions().len()),
            "AntialiasList" => Some(self.samples().len()),
            _ => None,
        }
    }

    /// `[Movies] FirstRun` (`ClientOptions` +0x540): set unless the file says 0, for `CClientOptions::CClientOptions` writes 1
    /// there before the ini is read (0x005EC1A1). While it is set a movie's skip is refused
    /// (`GameModeMovie::HandleMessage_SkipMovieMessage` 0x006DC130, at 0x006DC139).
    pub fn first_run(&self) -> bool {
        self.values
            .get("Movies.FirstRun")
            .is_none_or(|v| v.trim().parse::<i32>().ok().is_none_or(|n| n != 0))
    }

    /// `[DebugOptions] DisableMovies` (ClientOptions +0x6C4): registered false (`DebugOptions::DebugOptions` 0x006F8A80), read
    /// from the file at the start by `DebugOptions::LoadFromDragonAgeIni` (0x006F9F60, from `CClientOptions::LoadFromDragonAgeIni`
    /// 0x005E6600), its key found whatever its case, its text taken as the bool attribute takes it (`SetFromText` 0x00489C40,
    /// a stream's `>> bool`): 0 clears it, 1 sets it, and any other text leaves the registered false. INFERRED: that a text
    /// beginning with a number and going on past it (`1x`) leaves the false, as a whole-text match would (the stream's
    /// own `>> bool` is an inference listed on #169).
    pub fn disable_movies(&self) -> bool {
        const KEY: &str = "DebugOptions.DisableMovies";
        const REGISTERED: bool = false;
        let text = self
            .values
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(KEY))
            .map(|(_, v)| v.trim());
        match text.and_then(|t| t.parse::<i64>().ok()) {
            Some(0) => false,
            Some(1) => true,
            _ => REGISTERED,
        }
    }

    /// `GameModePregame::Enter` (0x0064CB50, at 0x0064CCE2): a FirstRun still set is cleared (slot 0x54 with 0) and the options saved
    /// (`CClientOptions::SaveToDragonAgeIni`; here Paragon's own file, the caller's `commit`). Whether it was set.
    pub fn end_first_run(&mut self) -> bool {
        if !self.first_run() {
            return false;
        }
        self.values.insert("Movies.FirstRun".to_owned(), "0".to_owned());
        true
    }

    /// `Renderer::SetLowEndHardwareMode` (0x004591C0), which the renderer's start (`StartRenderer` 0x00529D44) calls with
    /// whether the device lacks the capability it asks for (slot 0xC with 3 on the device's caps, 0x00529D2C): `g_lowEndHardwareMode`
    /// (0x00C1EB51) takes it, then for a low-end device the detail is 0 (`SetGraphicsDetailLevel(0)`, 0x004591D6) and, the
    /// client options being there, `VideoOptions.GraphicsDetailLevel` (+0x4F0) is set to 0 and `ForceLowSettings` (+0x500) to 1
    /// (slot 0x54, 0x004591F3 and 0x00459206); for any other device `ForceLowSettings` is set to 0 (0x0045921F), whatever the
    /// file said. Here the options are the client options, and the detail the start-up then applies is the option's, so a
    /// low-end device starts at 0. The flag also makes every later `SetGraphicsDetailLevel` apply 0 (0x00458EBD); Paragon's
    /// device has the capability (the app's `load` gives false), so that is never the case.
    pub fn set_low_end_hardware_mode(&mut self, low_end: bool) {
        /// The level a low-end device is given: the 0 pushed at 0x004591D4 and 0x004591F1.
        const LOW_END_DETAIL: &str = "0";
        /// `ForceLowSettings` for a low-end device: the 1 pushed at 0x00459204.
        const FORCED: &str = "1";
        /// `ForceLowSettings` for any other device: the 0 pushed at 0x0045921D.
        const NOT_FORCED: &str = "0";
        if low_end {
            self.set("VideoOptions.GraphicsDetailLevel", LOW_END_DETAIL);
            self.set("VideoOptions.ForceLowSettings", FORCED);
        } else {
            self.set("VideoOptions.ForceLowSettings", NOT_FORCED);
        }
    }

    /// The start-up list (`GameModeMovie::PlayStartupMovies` 0x006DC730, each name by `CClientOptions::GetStartupMovie` 0x006DBFE0):
    /// `[Movies] 0` to `9` as given, a name that is empty or `(UNASSIGNED)` left out, none at all where `DisableIntroMovies` is
    /// set (the byte at +0x530).
    pub fn startup_movies(&self) -> Vec<String> {
        let value = |key: &str| self.get(&["Movies", key]);
        if value("DisableIntroMovies").is_some_and(|v| v.trim() != "0") {
            return Vec::new();
        }
        (0..10)
            .filter_map(|n| value(&n.to_string()))
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty() && v != "(UNASSIGNED)")
            .collect()
    }

    /// `SetClientOptionMessage <option> <value>`. A choice from a list ([`SCREEN_RES_INDEX`], [`ANTIALIAS_INDEX`]) is held
    /// as the screen's value, and made the options by OK ([`Self::apply_video_selections`]).
    pub fn set(&mut self, option: &str, value: &str) {
        self.values.insert(option.to_owned(), value.trim().to_owned());
    }

    /// The screen's show (`GUIOptions::OnShow` 0x0072EBE0): the live values copied into the backup that a close puts back,
    /// then the choices' lists built again (`CopyToSaved` 0x005E4880 with `true`, so [`Self::build_resolution_choices`]). The
    /// copy is of the six groups' options (0x005E4880's loop over +0x570), which the choices are not among, so the choices
    /// are dropped before the copy here, where they share the values.
    pub fn backup(&mut self) {
        self.build_resolution_choices();
        self.kept = self.values.clone();
    }

    /// `CClientOptions::BuildResolutionChoices` (0x005E40F0): the resolutions and anti-aliasing levels listed are made again
    /// from the options, and each choice set back to the current one's place (its index set to 0, then to the entry equal
    /// to the option). Here the lists and the current places are derived from the options ([`Self::get`]), so a choice not
    /// yet applied is dropped.
    pub fn build_resolution_choices(&mut self) {
        self.values.remove(SCREEN_RES_INDEX);
        self.values.remove(ANTIALIAS_INDEX);
    }

    /// Cancel: the kept values are put back.
    pub fn revert(&mut self) -> usize {
        let changed = self
            .values
            .iter()
            .filter(|(k, v)| self.kept.get(*k) != Some(*v))
            .count()
            + self.kept.keys().filter(|k| !self.values.contains_key(*k)).count();
        self.values = self.kept.clone();
        changed
    }

    /// Restore Defaults of a tab: its options take the start values.
    pub fn restore(&mut self, group: i32) {
        for (_, option, value) in DEFAULTS.iter().filter(|d| d.0 == group) {
            // The window's own size is not a default.
            if option.contains("Resolution") {
                continue;
            }
            self.values.insert((*option).to_owned(), (*value).to_owned());
        }
    }

    pub fn difficulty(&self) -> i32 {
        self.number("GameOptions.DifficultyLevel") as i32
    }

    pub fn subtitles(&self) -> i32 {
        self.number(SUBTITLES_LEVEL) as i32
    }

    /// The text's language ([`LOCALE`]) as read: empty where the file gives none, as the constructor starts it.
    pub fn locale(&self) -> &str {
        self.text(LOCALE).unwrap_or_default()
    }

    /// The voice's language ([`VO_LANGUAGE`]) as read: empty where the file gives none.
    pub fn vo_language(&self) -> &str {
        self.text(VO_LANGUAGE).unwrap_or_default()
    }

    /// `EclipseGame::SetUpFileAliases` (0x0040F000) with the languages the install settles on (`locale`, `voice`: DAOLib's
    /// `install::SettledLanguages`, which checks each against the install's files with `ECFileAccess::FindLanguageEntry`
    /// 0x00409EA0): each is set to what it settled on (0x0040F593 for the voice, 0x0040F8C0 for the locale, each followed
    /// by `SaveToDragonAgeIni` 0x005E6280 where it changed). Where both started empty (the tests at 0x0040F39F and
    /// 0x0040F3C0 against the empty constant 0x00ADEF14) and they settle on different languages (0x0040F957,
    /// `std::wstring::compare` through 0x004C0E50: case counts), the subtitles are turned on (0x0040F96F): a text-only
    /// translation, whose voice is another language's, starts with its lines shown. Answers whether an option changed,
    /// for the caller to save. The voice is settled only where the command line gave no voice override (`EclipseGame`
    /// +0x218, `GetVOLanguageOverride` 0x005DD7D0, compared with "" at 0x0040F433); Paragon has no command line, so it
    /// always is.
    pub fn settle_languages(&mut self, locale: &str, voice: &str) -> bool {
        let unset = self.locale().is_empty() && self.vo_language().is_empty();
        let before = self.values.clone();
        self.values.insert(VO_LANGUAGE.to_owned(), voice.to_owned());
        self.values.insert(LOCALE.to_owned(), locale.to_owned());
        if unset && locale != voice {
            self.values
                .insert(SUBTITLES_LEVEL.to_owned(), SUBTITLES_FOR_ANOTHER_VOICE.to_owned());
        }
        self.values != before
    }
}

/// The options screen as its movie reads it: the client's options below `ClientOptions` (`CClientOptions`, [`Options`])
/// and the key list of the Controls tab below `InputMappings` (`Eclipse::GroupedInputMappings`: per action its
/// `Description` +0x78, `PrimaryMappedKey` +0xA0, `SecondaryMappedKey` +0xC8 and the two remapping switches +0x58, +0x68,
/// registered by the constructor 0x00894140; DAOLib dev/GUI.md).
impl crate::gui::tree::Tree {
    /// A path below `ClientOptions`: the game's options; online features are off, Paragon being offline.
    pub(crate) fn client_options_path(&self, rest: &[&str]) -> Option<String> {
        match rest {
            ["OnlineOptions", "EnableOnlineFeatures"] => Some("0".into()),
            _ => self.options.get(rest),
        }
    }

    /// A path below `InputMappings`: an action's keys as bound now, its label, whether it waits for a key, and the last
    /// remap's report.
    pub(crate) fn input_mappings_path(&self, rest: &[&str]) -> Option<String> {
        match rest {
            ["Mappings", name, which @ ("PrimaryMappedKey" | "SecondaryMappedKey")] => {
                let slot = usize::from(*which == "SecondaryMappedKey");
                let from_table = self.keys.get(*name).map(|k| k[slot].clone());
                Some(match (*name, slot) {
                    // Not in keymap.gda: set in code (0x006E2FD0), not remappable.
                    ("PerformPrimaryAction", 0) => "Right-click".to_owned(),
                    ("PerformSecondaryAction", 0) => "Shift + Right-click".to_owned(),
                    _ => from_table.unwrap_or_default(),
                })
            }
            ["Mappings", name, "Description"] => Some(self.key_descriptions.get(*name).cloned().unwrap_or_default()),
            ["Mappings", name, which @ ("RemappingPrimary" | "RemappingSecondary")] => {
                let slot = usize::from(*which == "RemappingSecondary");
                let waiting = crate::input::tables::Action::ALL
                    .into_iter()
                    .find(|a| a.name() == *name)
                    .is_some_and(|a| self.remapping.flag(a, slot));
                Some(u8::from(waiting).to_string())
            }
            ["RemappingError"] => Some(self.remapping_error.clone()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> Options {
        Options::from_texts(
            Some("[GameOptions]\nDifficultyLevel=2\n[VideoOptions]\nResolutionWidth=1920\nResolutionHeight=1200\n"),
            None,
        )
    }

    /// With no line in the file the graphics detail is the constructor's 3 (0x005EBE00), so an area keeps its detail creatures.
    #[test]
    fn the_graphics_detail_starts_at_the_constructors_3() {
        assert_eq!(
            Options::from_texts(None, None).number("VideoOptions.GraphicsDetailLevel"),
            // The value `CClientOptions::CClientOptions` (0x005E7DD0) stores at 0x005EBE00.
            3.0
        );
    }

    /// `EclipseGame::InitializeGraphics` (0x0040E4F0) gives `SetTextureQuality` the option at +0x4A0 as read: no clamp to
    /// 0..2 (0x0040E601 to 0x0040E60D), so 5 stays 5 and -1 stays -1.
    #[test]
    fn the_texture_quality_is_given_unclamped() {
        let of =
            |v: &str| Options::from_texts(Some(&format!("[VideoOptions]\nTexturePack={v}\n")), None).texture_quality();
        assert_eq!(of("0"), 0);
        assert_eq!(of("1"), 1);
        assert_eq!(of("2"), 2);
        assert_eq!(of("5"), 5);
        assert_eq!(of("-1"), -1);
    }

    /// `[Movies] FirstRun` is set unless the file says 0 (`CClientOptions::CClientOptions` writes 1 before the ini is read,
    /// 0x005EC1A1), and the start menu's mode clears it (`GameModePregame::Enter` 0x0064CB50 (at 0x0064CCE2)), once, into Paragon's own file.
    #[test]
    fn first_run_is_set_until_the_start_menu_clears_it() {
        let mut o = options();
        assert!(o.first_run(), "no key: the constructor's 1");
        assert!(o.end_first_run() && !o.first_run());
        assert!(!o.end_first_run(), "cleared once");
        assert!(o.commit().contains("FirstRun=0"));
        let o = Options::from_texts(Some("[Movies]\nFirstRun=0\n"), None);
        assert!(!o.first_run());
    }

    /// The options as a file gives them: detail 2, ForceLowSettings 1, shadows on.
    fn low_end_file() -> Options {
        Options::from_texts(
            Some("[VideoOptions]\nGraphicsDetailLevel=2\nForceLowSettings=1\nEnableShadows=1\nTexturePack=1\n"),
            None,
        )
    }

    /// SetLowEndHardwareMode 0x004591C0, a capable device: ForceLowSettings (+0x500) is set to 0 (0x0045921F), whatever the
    /// file said.
    #[test]
    fn a_capable_device_clears_force_low_settings_0x0045921f() {
        let mut o = low_end_file();
        o.set_low_end_hardware_mode(false);
        assert_eq!(o.get(&["VideoOptions", "ForceLowSettings"]).as_deref(), Some("0"));
    }

    /// SetLowEndHardwareMode 0x004591C0, a capable device: the detail (+0x4F0) is not written on that path (0x0045920A on).
    #[test]
    fn a_capable_device_keeps_the_detail_0x0045920a() {
        let mut o = low_end_file();
        o.set_low_end_hardware_mode(false);
        assert_eq!(o.get(&["VideoOptions", "GraphicsDetailLevel"]).as_deref(), Some("2"));
    }

    /// SetLowEndHardwareMode 0x004591C0, a low-end device: the detail (+0x4F0) is set to 0 (0x004591F3).
    #[test]
    fn a_low_end_device_sets_the_detail_to_0_0x004591f3() {
        let mut o = low_end_file();
        o.set_low_end_hardware_mode(true);
        assert_eq!(o.get(&["VideoOptions", "GraphicsDetailLevel"]).as_deref(), Some("0"));
    }

    /// SetLowEndHardwareMode 0x004591C0, a low-end device: ForceLowSettings (+0x500) is set to 1 (0x00459206), from 0 too.
    #[test]
    fn a_low_end_device_sets_force_low_settings_0x00459206() {
        let mut o = Options::from_texts(Some("[VideoOptions]\nForceLowSettings=0\n"), None);
        o.set_low_end_hardware_mode(true);
        assert_eq!(o.get(&["VideoOptions", "ForceLowSettings"]).as_deref(), Some("1"));
    }

    /// SetLowEndHardwareMode 0x004591C0, a low-end device: the detail applied is 0 (SetGraphicsDetailLevel(0), 0x004591D6), so
    /// the start-up's shadow maps are at level 0 and off though the file asks for shadows; a capable device keeps the file's.
    #[test]
    fn a_low_end_device_starts_at_detail_0_with_no_shadows_0x004591d6() {
        use crate::rendering::shadow_maps::{ShadowMaps, graphics_detail_of};
        let mut o = low_end_file();
        o.set_low_end_hardware_mode(true);
        assert_eq!(graphics_detail_of(&o), 0);
        assert!(!ShadowMaps::at_start(&o).enabled());
        let mut o = low_end_file();
        o.set_low_end_hardware_mode(false);
        assert_eq!(graphics_detail_of(&o), 2);
        assert!(ShadowMaps::at_start(&o).enabled());
    }

    /// SetLowEndHardwareMode 0x004591C0 writes only +0x4F0 and +0x500: the other options keep the file's values.
    #[test]
    fn the_low_end_mode_leaves_the_other_options_0x004591c0() {
        for low_end in [false, true] {
            let mut o = low_end_file();
            o.set_low_end_hardware_mode(low_end);
            assert_eq!(o.get(&["VideoOptions", "EnableShadows"]).as_deref(), Some("1"));
            assert_eq!(o.get(&["VideoOptions", "TexturePack"]).as_deref(), Some("1"));
            assert_eq!(o.get(&["GameOptions", "DifficultyLevel"]).as_deref(), Some("1"));
        }
    }

    #[test]
    fn the_games_values_are_read_by_option() {
        let o = options();
        assert_eq!(o.get(&["GameOptions", "DifficultyLevel"]).as_deref(), Some("2"));
        // A key the file lacks has the start value.
        assert_eq!(o.get(&["GameOptions", "ShowGore"]).as_deref(), Some("1"));
        assert_eq!(o.get(&["Nothing", "Here"]), None);
    }

    #[test]
    fn the_resolution_is_a_list_with_the_configured_size_in_it() {
        let mut o = options();
        let n = o.count("ScreenResList").unwrap();
        let at = o.get(&["ScreenResIndex"]).unwrap().parse::<usize>().unwrap();
        assert_eq!(
            o.get(&["ScreenResList", &at.to_string()]).as_deref(),
            Some("1920 x 1200")
        );
        o.set("ScreenResIndex", "1");
        // The choice is made the resolution by OK (`ApplyVideoSelections` 0x005DEE10, from the save).
        o.commit();
        assert_eq!(o.get(&["VideoOptions", "ResolutionWidth"]).as_deref(), Some("1024"));
        assert_eq!(o.count("ScreenResList"), Some(n));
    }

    /// An entry of a list the movie reads, as numbers: a resolution's width and height.
    fn listed(o: &Options, n: usize) -> (u32, u32) {
        let text = o.get(&["ScreenResList", &n.to_string()]).unwrap();
        let (w, h) = text.split_once(" x ").unwrap();
        (w.parse().unwrap(), h.parse().unwrap())
    }

    /// `ApplyVideoSelections` (0x005DEE10): a resolution choice in its list becomes ResolutionWidth and ResolutionHeight
    /// (0x005DEE92, 0x005DEED5) at the apply, and not before: while the screen is open the choice is the screen's alone,
    /// and a close (`RevertAll`) puts it back.
    #[test]
    fn a_resolution_choice_in_its_list_becomes_the_resolution_at_the_apply() {
        let mut o = options();
        let want = listed(&o, 1);
        o.set(SCREEN_RES_INDEX, "1");
        assert_eq!(o.get(&[SCREEN_RES_INDEX]).as_deref(), Some("1"));
        assert_eq!(o.resolution(), (1920, 1200), "not applied before the apply");
        o.apply_video_selections();
        assert_eq!(o.resolution(), want);
        // A close before OK: the choice is gone, the resolution as it was.
        let mut o = options();
        o.backup();
        o.set(SCREEN_RES_INDEX, "1");
        o.revert();
        o.commit();
        assert_eq!(o.resolution(), (1920, 1200));
    }

    /// A resolution choice below 0 (JL 0x005DEE24) or at or past the list's end (JGE 0x005DEE4C) changes nothing.
    #[test]
    fn a_resolution_choice_out_of_its_list_changes_nothing() {
        let o = options();
        let n = o.count("ScreenResList").unwrap();
        for bad in ["-1".to_owned(), n.to_string(), (n + 5).to_string()] {
            let mut o = options();
            o.set(SCREEN_RES_INDEX, &bad);
            o.apply_video_selections();
            assert_eq!(o.resolution(), (1920, 1200), "{bad}");
        }
    }

    /// An anti-aliasing choice in its list becomes AntialiasingLevel (0x005DEFCC); one below 0 (0x005DEF5E) or past the
    /// end (0x005DEF8D) changes nothing.
    #[test]
    fn an_antialiasing_choice_in_its_list_becomes_the_level() {
        let mut o = options();
        o.set(ANTIALIAS_INDEX, "2");
        o.apply_video_selections();
        assert_eq!(o.number("VideoOptions.AntialiasingLevel"), SAMPLES[2] as f32);
        for bad in ["-1".to_owned(), SAMPLES.len().to_string()] {
            let mut o = options();
            o.set("VideoOptions.AntialiasingLevel", "4");
            o.set(ANTIALIAS_INDEX, &bad);
            o.apply_video_selections();
            assert_eq!(o.number("VideoOptions.AntialiasingLevel"), 4.0, "{bad}");
        }
    }

    /// Each choice is applied on its own: an out-of-range one skips its own block only (0x005DEE24 to 0x005DEED7).
    #[test]
    fn each_choice_is_applied_on_its_own() {
        let mut o = options();
        o.set(SCREEN_RES_INDEX, "-1");
        o.set(ANTIALIAS_INDEX, "1");
        o.apply_video_selections();
        assert_eq!(o.resolution(), (1920, 1200));
        assert_eq!(o.number("VideoOptions.AntialiasingLevel"), SAMPLES[1] as f32);
        let mut o = options();
        let want = listed(&o, 0);
        o.set(SCREEN_RES_INDEX, "0");
        o.set(ANTIALIAS_INDEX, "99");
        o.apply_video_selections();
        assert_eq!(o.resolution(), want);
        assert_eq!(o.number("VideoOptions.AntialiasingLevel"), 0.0);
    }

    /// The vsync global (0x00C1EB50) is UseVSync as of the last apply (0x005DF071): a change on the screen takes effect at
    /// OK, and a close before it leaves the vsync as it was.
    #[test]
    fn the_vsync_follows_usevsync_at_the_apply() {
        let mut o = Options::from_texts(Some("[VideoOptions]\nUseVSync=1\n"), None);
        assert!(o.vsync());
        o.backup();
        o.set("VideoOptions.UseVSync", "0");
        assert!(o.vsync(), "not before the apply");
        o.revert();
        assert!(o.vsync());
        o.set("VideoOptions.UseVSync", "0");
        o.commit();
        assert!(!o.vsync());
    }

    /// The save (`SaveToDragonAgeIni` 0x005E6280) applies the choices before it writes, so the chosen resolution is what is
    /// written and kept.
    #[test]
    fn the_save_writes_the_applied_resolution() {
        let mut o = options();
        let (w, h) = listed(&o, 0);
        o.set(SCREEN_RES_INDEX, "0");
        let text = o.commit();
        assert!(text.contains(&format!("ResolutionWidth={w}\n")), "{text}");
        assert!(text.contains(&format!("ResolutionHeight={h}\n")), "{text}");
        // Kept: a close after OK keeps it.
        o.revert();
        assert_eq!(o.resolution(), (w, h));
    }

    /// `CreateMainWindow` (0x00416760) makes the window's client area the client options' ResolutionWidth (+0x420) by
    /// ResolutionHeight (+0x430), and records that same size: the file's values, Paragon's own file over the game's, and
    /// the options' start values where neither file has them.
    #[test]
    fn the_main_window_is_made_at_the_options_resolution() {
        let game = "[VideoOptions]\nResolutionWidth=1600\nResolutionHeight=900\n";
        assert_eq!(Options::from_texts(Some(game), None).resolution(), (1600, 900));
        // Width and height are read separately: Paragon's file changing one keeps the game's other.
        let own = "[VideoOptions]\nResolutionWidth=1280\n";
        assert_eq!(Options::from_texts(Some(game), Some(own)).resolution(), (1280, 900));
        let start = |k: &str| DEFAULTS.iter().find(|d| d.1 == k).unwrap().2.parse::<u32>().unwrap();
        assert_eq!(
            Options::from_texts(None, None).resolution(),
            (
                start("VideoOptions.ResolutionWidth"),
                start("VideoOptions.ResolutionHeight")
            )
        );
        // The width is not taken for the height, nor the other way round.
        let tall = "[VideoOptions]\nResolutionWidth=700\nResolutionHeight=1000\n";
        assert_eq!(Options::from_texts(Some(tall), None).resolution(), (700, 1000));
    }

    /// The start value of an option, from the options' table.
    fn start(option: &str) -> &'static str {
        DEFAULTS.iter().find(|d| d.1 == option).unwrap().2
    }

    fn game(text: &str) -> Options {
        Options::from_texts(Some(text), None)
    }

    /// `LoadGroupFromIni` (0x005DE2B0): an option whose key is in its section takes the file's value (slot 0x28, 0x005DE498).
    #[test]
    fn an_options_key_in_the_file_sets_it() {
        let o = game("[GameOptions]\nDifficultyLevel=3\n[VideoOptions]\nResolutionWidth=1600\nResolutionHeight=900\n");
        assert_eq!(o.difficulty(), 3);
        assert_eq!(o.resolution(), (1600, 900));
        assert_eq!(o.get(&["GameOptions", "DifficultyLevel"]).as_deref(), Some("3"));
    }

    /// A missing key or an empty value is a failed read (ReadIniString's count of 0, 0x004E1CA2): the option keeps its start
    /// value, not an empty one.
    #[test]
    fn a_missing_or_empty_value_keeps_the_start_value() {
        let o = game("[GameOptions]\nDifficultyLevel=\n[VideoOptions]\nResolutionWidth=  \n");
        assert_eq!(
            o.get(&["GameOptions", "DifficultyLevel"]).as_deref(),
            Some(start("GameOptions.DifficultyLevel"))
        );
        assert_eq!(
            o.get(&["VideoOptions", "ResolutionWidth"]).as_deref(),
            Some(start("VideoOptions.ResolutionWidth"))
        );
        assert_eq!(
            o.get(&["VideoOptions", "ResolutionHeight"]).as_deref(),
            Some(start("VideoOptions.ResolutionHeight"))
        );
    }

    /// A value exactly 0xFF or 0xFE units long is a failed read whatever it is (0x004E1C66, 0x004E1C6E); one unit fewer or
    /// more is read.
    #[test]
    fn a_value_0xff_or_0xfe_units_long_is_not_read() {
        let gore = start("GameOptions.ShowGore");
        for n in NOT_READ_LENGTHS {
            let o = game(&format!("[GameOptions]\nShowGore={}\n", "7".repeat(n)));
            assert_eq!(o.get(&["GameOptions", "ShowGore"]).as_deref(), Some(gore), "{n}");
        }
        for n in [0xFD, 0x100] {
            let v = "7".repeat(n);
            let o = game(&format!("[GameOptions]\nShowGore={v}\n"));
            assert_eq!(o.get(&["GameOptions", "ShowGore"]), Some(v), "{n}");
        }
    }

    /// `(UNASSIGNED)` is read as the empty string (0x004E1C94), and is read: the option is set to it, not left at its start.
    #[test]
    fn unassigned_is_read_as_the_empty_string() {
        let o = game(&format!(
            "[GameOptions]\nDifficultyLevel={UNASSIGNED}\n[Movies]\n0={UNASSIGNED}\n"
        ));
        assert_eq!(o.get(&["GameOptions", "DifficultyLevel"]).as_deref(), Some(""));
        assert_eq!(o.get(&["Movies", "0"]).as_deref(), Some(""));
        // Only the whole value: one with more in it is kept as it is.
        let o = game(&format!("[Movies]\n0={UNASSIGNED}x\n"));
        assert_eq!(o.get(&["Movies", "0"]), Some(format!("{UNASSIGNED}x")));
    }

    /// The value is `GetPrivateProfileStringW`'s (0x004E1C5E, a 0x200-unit buffer): quotes around it go, and one unit
    /// fewer than the buffer is kept.
    #[test]
    fn a_value_loses_its_quotes_and_is_cut_to_the_buffer() {
        let o = game("[GameOptions]\nDifficultyLevel=\"3\"\nShowGore='0'\n");
        assert_eq!(o.difficulty(), 3);
        assert_eq!(o.get(&["GameOptions", "ShowGore"]).as_deref(), Some("0"));
        let o = game(&format!("[Movies]\n0={}\n", "y".repeat(PROFILE_BUFFER + 10)));
        assert_eq!(o.get(&["Movies", "0"]).map(|v| v.len()), Some(PROFILE_BUFFER - 1));
        // Quotes that hold nothing leave an empty value: a failed read.
        let o = game("[GameOptions]\nDifficultyLevel=\"\"\n");
        assert_eq!(
            o.get(&["GameOptions", "DifficultyLevel"]).as_deref(),
            Some(start("GameOptions.DifficultyLevel"))
        );
    }

    /// Section and key are matched without case, under the option's own name, and the first copy of a key is the one read,
    /// an empty first copy too (`GetPrivateProfileStringW`'s lookup, 0x004E1C5E).
    #[test]
    fn keys_match_without_case_and_the_first_copy_is_read() {
        let o = game("[videooptions]\nresolutionwidth=1600\nRESOLUTIONHEIGHT=900\nResolutionHeight=600\n");
        assert_eq!(o.resolution(), (1600, 900));
        assert_eq!(o.get(&["VideoOptions", "ResolutionWidth"]).as_deref(), Some("1600"));
        let o = game("[GameOptions]\nDifficultyLevel=\nDifficultyLevel=3\n");
        assert_eq!(
            o.get(&["GameOptions", "DifficultyLevel"]).as_deref(),
            Some(start("GameOptions.DifficultyLevel"))
        );
        // What the file gives is the game's: an option the player leaves alone is not written into Paragon's file.
        let mut o = game("[gameoptions]\ndifficultylevel=3\n");
        assert!(!o.commit().contains("DifficultyLevel"));
    }

    /// `GetStartupMovie` (0x006DBFE0): an index in the list gives that entry's name, and `PlayStartupMovies` (0x006DC730)
    /// asks for them in index order, whatever the order of the file's lines.
    #[test]
    fn each_startup_index_gives_its_own_name_in_index_order() {
        let o = game("[Movies]\n2=c.bik\n0=a.bik\n1=b.bik\n");
        assert_eq!(o.startup_movies(), ["a.bik", "b.bik", "c.bik"]);
    }

    /// An index past the list's end gives the empty name (0x006DC025), which is not queued: a key past the list is no movie,
    /// and no list at all is no movies.
    #[test]
    fn a_startup_index_past_the_list_gives_nothing() {
        let o = game("[Movies]\n0=a.bik\n10=x.bik\n");
        assert_eq!(o.startup_movies(), ["a.bik"]);
        assert!(game("[GameOptions]\nDifficultyLevel=2\n").startup_movies().is_empty());
    }

    /// `PlayStartupMovies` (0x006DC730) queues only a name whose length is not 0: an empty or unset entry, and one the load
    /// read as `(UNASSIGNED)`, is left out, and the names after it still play.
    #[test]
    fn an_empty_startup_entry_is_skipped_and_the_rest_play() {
        let o = game(&format!("[Movies]\n0=\n1={UNASSIGNED}\n3=d.bik\n9=e.bik\n"));
        assert_eq!(o.startup_movies(), ["d.bik", "e.bik"]);
    }

    /// `DebugOptions::LoadFromDragonAgeIni` (0x006F9F60): `[DebugOptions] DisableMovies` is read whatever its key's case, 1
    /// sets it and 0 clears it (`SetFromText` 0x00489C40); absent, or a text that is neither, it stays false as registered
    /// (0x006F8A80).
    #[test]
    fn disable_movies_is_the_debug_options_bool() {
        assert!(!game("[Movies]\n0=a.bik\n").disable_movies(), "registered false");
        assert!(game("[DebugOptions]\nDisableMovies=1\n").disable_movies());
        assert!(game("[debugoptions]\ndisablemovies = 1\n").disable_movies());
        assert!(!game("[DebugOptions]\nDisableMovies=0\n").disable_movies());
        assert!(!game("[DebugOptions]\nDisableMovies=2\n").disable_movies());
        assert!(!game("[DebugOptions]\nDisableMovies=true\n").disable_movies());
        assert!(
            !game("[Movies]\nDisableMovies=1\n").disable_movies(),
            "another section's key"
        );
    }

    /// `PlayStartupMovies` (0x006DC730) reads `DisableIntroMovies` (ClientOptions +0x530, 0x006DC765) first: set, nothing
    /// is queued whatever the list holds (0x006DC76C to 0x006DC861); 0 or absent, the list plays.
    #[test]
    fn disable_intro_movies_queues_nothing_and_zero_plays_the_list() {
        let list = "[Movies]\n0=a.bik\n1=b.bik\n";
        assert!(
            game(&format!("{list}DisableIntroMovies=1\n"))
                .startup_movies()
                .is_empty()
        );
        assert_eq!(
            game(&format!("{list}DisableIntroMovies=0\n")).startup_movies(),
            ["a.bik", "b.bik"]
        );
        assert_eq!(game(list).startup_movies(), ["a.bik", "b.bik"]);
    }

    /// A list whose every entry is empty queues nothing (each skipped at 0x006DC7E2), so the queue stays empty and
    /// `PlayStartupMovies` (0x006DC730) answers false (0x006DC818 to 0x006DC861): no list to play.
    #[test]
    fn a_list_of_only_empty_entries_is_no_list() {
        let o = game(&format!("[Movies]\n0=\n1={UNASSIGNED}\n2=\n"));
        assert!(o.startup_movies().is_empty());
    }

    /// The place in the resolutions listed of a size, as the movie reads the list.
    fn place_of(o: &Options, size: (u32, u32)) -> String {
        let n = o.count("ScreenResList").unwrap();
        (0..n).find(|&i| listed(o, i) == size).unwrap().to_string()
    }

    /// `GUIOptions::OnShow` (0x0072EBE0, `CopyToSaved` 0x005E4880): the options as they are at the show are what a close
    /// puts back, not those of an earlier show.
    #[test]
    fn the_show_saves_the_options_as_they_are_then() {
        let mut o = options();
        o.backup();
        o.set("GameOptions.DifficultyLevel", "3");
        // A second show, with no OK between: the backup is now 3.
        o.backup();
        o.set("GameOptions.DifficultyLevel", "0");
        o.revert();
        assert_eq!(o.difficulty(), 3);
    }

    /// The show builds the choices again (`BuildResolutionChoices` 0x005E40F0, from `CopyToSaved`'s `true` at 0x0072EBE9):
    /// a choice made and not applied is gone, the screen reads the current resolution's and level's places, and an OK
    /// after the show applies nothing of the old choice.
    #[test]
    fn the_show_sets_the_choices_back_to_the_current_options() {
        let mut o = options();
        o.set("VideoOptions.AntialiasingLevel", "4");
        let resolution = place_of(&o, (1920, 1200));
        let level = SAMPLES.iter().position(|&s| s == 4).unwrap().to_string();
        o.set(SCREEN_RES_INDEX, "0");
        o.set(ANTIALIAS_INDEX, "0");
        o.backup();
        assert_eq!(o.get(&[SCREEN_RES_INDEX]), Some(resolution));
        assert_eq!(o.get(&[ANTIALIAS_INDEX]), Some(level));
        o.commit();
        assert_eq!(o.resolution(), (1920, 1200));
        assert_eq!(o.number("VideoOptions.AntialiasingLevel"), 4.0);
        // A close after the show does not bring the old choice back.
        let mut o = options();
        o.set(SCREEN_RES_INDEX, "0");
        o.backup();
        o.revert();
        o.commit();
        assert_eq!(o.resolution(), (1920, 1200));
    }

    /// The show applies nothing: the resolution, the anti-aliasing level and the vsync are as they were before it.
    #[test]
    fn the_show_applies_nothing() {
        let mut o = Options::from_texts(
            Some("[VideoOptions]\nResolutionWidth=1920\nResolutionHeight=1200\nUseVSync=1\nAntialiasingLevel=2\n"),
            None,
        );
        o.set("VideoOptions.UseVSync", "0");
        o.set(SCREEN_RES_INDEX, "0");
        o.set(ANTIALIAS_INDEX, "3");
        o.backup();
        assert!(o.vsync(), "the vsync waits for the apply");
        assert_eq!(o.resolution(), (1920, 1200));
        assert_eq!(o.number("VideoOptions.AntialiasingLevel"), 2.0);
    }

    /// `GUIOptions::Close` (0x0072EC00, `RevertAll` 0x005E5F60 copying every group back from the saved options): every value
    /// changed while the screen was up is the show's again, in each group, and one set that the show did not have is gone.
    #[test]
    fn close_0x0072ec00_puts_every_option_back_to_the_shows() {
        let mut o = options();
        o.set("GameOptions.DifficultyLevel", "3");
        o.backup();
        o.set("GameOptions.DifficultyLevel", "0");
        o.set("GameOptions.ShowGore", "0");
        o.set("VideoOptions.UseVSync", "0");
        o.set("AudioOptions.MusicVolume", "7");
        o.set("Nothing.Here", "1");
        o.revert();
        assert_eq!(o.difficulty(), 3);
        assert_eq!(
            o.get(&["GameOptions", "ShowGore"]).as_deref(),
            Some(start("GameOptions.ShowGore"))
        );
        assert_eq!(
            o.get(&["VideoOptions", "UseVSync"]),
            options().get(&["VideoOptions", "UseVSync"])
        );
        assert_eq!(
            o.get(&["AudioOptions", "MusicVolume"]).as_deref(),
            Some(start("AudioOptions.MusicVolume"))
        );
        assert_eq!(o.get(&["Nothing", "Here"]), None);
        assert_eq!(o.resolution(), (1920, 1200));
    }

    /// The close's copy of the video group rebuilds the choices (`CopyTabFrom` 0x005E49C0, group 4 ->
    /// `BuildResolutionChoices` 0x005E40F0): a resolution or anti-aliasing choice not applied is dropped, the screen reads the
    /// current options' places again, and an OK after the close applies nothing of it.
    #[test]
    fn close_0x0072ec00_drops_a_choice_not_applied() {
        let mut o = options();
        o.set("VideoOptions.AntialiasingLevel", "4");
        o.commit();
        let resolution = place_of(&o, (1920, 1200));
        let level = SAMPLES.iter().position(|&s| s == 4).unwrap().to_string();
        o.backup();
        o.set(SCREEN_RES_INDEX, "0");
        o.set(ANTIALIAS_INDEX, "0");
        o.revert();
        assert_eq!(o.get(&[SCREEN_RES_INDEX]), Some(resolution));
        assert_eq!(o.get(&[ANTIALIAS_INDEX]), Some(level));
        o.commit();
        assert_eq!(o.resolution(), (1920, 1200));
        assert_eq!(o.number("VideoOptions.AntialiasingLevel"), 4.0);
    }

    /// A second close with nothing changed between (`RevertAll` 0x005E5F60 copying the same saved values again) changes no
    /// value: the options are as the first close left them.
    #[test]
    fn close_0x0072ec00_twice_changes_nothing_the_second_time() {
        let mut o = options();
        o.backup();
        o.set("GameOptions.DifficultyLevel", "0");
        o.set(SCREEN_RES_INDEX, "0");
        assert!(o.revert() > 0);
        let first = (o.difficulty(), o.get(&[SCREEN_RES_INDEX]), o.resolution());
        assert_eq!(o.revert(), 0);
        assert_eq!((o.difficulty(), o.get(&[SCREEN_RES_INDEX]), o.resolution()), first);
    }

    #[test]
    fn cancel_puts_back_what_ok_kept() {
        let mut o = options();
        o.set("GameOptions.DifficultyLevel", "3");
        assert_eq!(o.difficulty(), 3);
        o.revert();
        assert_eq!(o.difficulty(), 2);
        o.set("GameOptions.DifficultyLevel", "0");
        o.restore(0);
        assert_eq!(o.difficulty(), 1);
    }
}

#[cfg(test)]
mod profile_value_tests {
    use super::profile_value;

    /// The value the script sees is what the Win32 call returns for the file's text: quotes stripped, 511 characters at most.
    #[test]
    fn a_quoted_value_loses_its_quotes_and_a_long_one_is_cut() {
        assert_eq!(profile_value("\"a b\""), "a b");
        assert_eq!(profile_value("'x"), "'x");
        assert_eq!(profile_value(&"y".repeat(600)).len(), 511);
    }
}

#[cfg(test)]
mod kept_extra_tests {
    use super::*;

    /// The training modes seen are kept in Paragon's file and read back over the game's.
    #[test]
    fn the_training_modes_seen_are_kept_in_our_file() {
        let mut o = Options::from_texts(Some("[GameOptions]\nShowTutorials=1\n"), None);
        o.set("GameOptions.CompletedTraining", "5");
        let text = o.commit();
        assert!(text.contains("CompletedTraining=5"), "{text}");
        let back = Options::from_texts(Some("[GameOptions]\nShowTutorials=1\n"), Some(&text));
        assert_eq!(back.get(&["GameOptions", "CompletedTraining"]).as_deref(), Some("5"));
    }
}

#[cfg(test)]
mod settle_languages_tests {
    use super::*;

    /// `SetUpFileAliases` (0x0040F000): a first start (neither language in the file) on a text-only translation, Czech
    /// text over English voice, takes the two languages and turns the subtitles on, and the two are kept for the next
    /// start, which then leaves the subtitles as the player set them.
    #[test]
    fn a_first_start_with_a_voice_of_another_language_shows_subtitles() {
        let mut first = Options::from_texts(Some("[GameOptions]\nSubtitlesLevel=0\n"), None);
        assert_eq!((first.locale(), first.vo_language()), ("", ""));
        assert!(first.settle_languages("cs-cz", "en-us"));
        assert_eq!(first.subtitles(), 1);
        let kept = first.commit();
        let mut next = Options::from_texts(Some("[GameOptions]\nSubtitlesLevel=0\n"), Some(&kept));
        assert_eq!((next.locale(), next.vo_language()), ("cs-cz", "en-us"));
        next.set(SUBTITLES_LEVEL, "0");
        assert!(!next.settle_languages("cs-cz", "en-us"), "nothing changes once settled");
        assert_eq!(next.subtitles(), 0, "set languages never turn the subtitles on");
    }

    /// The subtitles stay as they are where the two settle on one language, or where either was in the file.
    #[test]
    fn one_language_or_a_set_one_leaves_the_subtitles() {
        let mut same = Options::from_texts(None, None);
        assert!(same.settle_languages("en-us", "en-us"));
        assert_eq!(same.subtitles(), 0);
        let mut given = Options::from_texts(Some("[GameOptions]\nLocale=cs-cz\n"), None);
        assert!(given.settle_languages("cs-cz", "en-us"));
        assert_eq!(given.subtitles(), 0);
    }
}

#[cfg(test)]
mod startup_list_tests {
    use super::*;

    /// The start-up list is the ini's `[Movies]` 0 to 9 in order, with the unassigned left out and none where the intro is
    /// disabled (PlayStartupMovies 0x006DC730).
    #[test]
    fn the_startup_list_is_the_inis_in_order() {
        let ini = "[Movies]
0=a.bik
1=(UNASSIGNED)
2=b.bik
3=
";
        assert_eq!(
            Options::from_texts(Some(ini), None).startup_movies(),
            ["a.bik", "b.bik"]
        );
        let off = format!(
            "{ini}DisableIntroMovies=1
"
        );
        assert!(Options::from_texts(Some(&off), None).startup_movies().is_empty());
    }
}

#[cfg(test)]
// Contracts of the device's reset as the options give it, through core's public API. Each test is named for the exe
// function whose behaviour it holds.
mod options_reset_tests {
    use super::*;

    /// D3DGraphicsDriverManager::ResetDevice 0x00865B40: the presentation interval follows `VideoOptions.UseVSync` each reset
    /// (0x00865B83): the display's refresh when it is set, immediate when it is not, so a change of the option is a change of the
    /// interval at the next apply (`ApplyVideoSelections` 0x005DEE10, from the save at OK).
    #[test]
    fn reset_device_0x00865b40_takes_the_vsync_from_the_options_each_time() {
        let mut options = Options::from_texts(None, None);
        options.set("VideoOptions.UseVSync", "1");
        options.commit();
        assert!(options.vsync());
        options.set("VideoOptions.UseVSync", "0");
        options.commit();
        assert!(!options.vsync());
    }

    /// 0x00865B40: a windowed device's back buffer is at least 200 by 200 (0x00865BBA, 0x00865BC2).
    #[test]
    fn reset_device_0x00865b40_keeps_the_back_buffer_at_least_two_hundred_square() {
        let mut options = Options::from_texts(None, None);
        options.set("VideoOptions.ResolutionWidth", "100");
        options.set("VideoOptions.ResolutionHeight", "768");
        assert_eq!(options.resolution(), (200, 768));
        options.set("VideoOptions.ResolutionWidth", "1280");
        options.set("VideoOptions.ResolutionHeight", "150");
        assert_eq!(options.resolution(), (1280, 200));
    }

    /// The options of a windowed 1920 by 1200 game, as the screen's show leaves them (the backup taken).
    fn shown() -> Options {
        let mut o = Options::from_texts(
            Some("[VideoOptions]\nResolutionWidth=1920\nResolutionHeight=1200\nFullScreen=0\nUseVSync=1\n"),
            None,
        );
        o.backup();
        o
    }

    fn mode(width: u32, height: u32, windowed: bool) -> Option<DisplayChange> {
        Some(DisplayChange::Mode(DisplayMode {
            width,
            height,
            windowed,
        }))
    }

    /// HandleMessage_CommitOptionsMessage 0x005E6B60 -> ApplyChangedOptions 0x005E1370: a FullScreen ticked on the screen
    /// (live, `SetClientOptionMessage`) asks nothing of the display until OK, which asks SetDisplayMode 0x004027E0 for the
    /// options' size, not windowed (SETZ 0x005E223F).
    #[test]
    fn apply_changed_options_0x005e1370_full_screen_ticked_sets_the_display_mode_at_ok() {
        let mut o = shown();
        o.set("VideoOptions.FullScreen", "1");
        assert_eq!(o.take_display_change(), None, "the tick alone applies nothing");
        o.commit_options_message();
        assert_eq!(o.take_display_change(), mode(1920, 1200, false));
        assert_eq!(o.take_display_change(), None, "taken once");
    }

    /// ApplyChangedOptions 0x005E1370 compares with the options kept (CopyToSaved 0x005E4880 at 0x005E7422 after it): a
    /// second OK with nothing changed asks nothing, and unticking asks for the windowed mode.
    #[test]
    fn apply_changed_options_0x005e1370_compares_with_the_options_kept_at_the_last_ok() {
        let mut o = shown();
        o.set("VideoOptions.FullScreen", "1");
        o.commit_options_message();
        o.take_display_change();
        o.commit_options_message();
        assert_eq!(o.take_display_change(), None);
        o.set("VideoOptions.FullScreen", "0");
        o.commit_options_message();
        assert_eq!(o.take_display_change(), mode(1920, 1200, true));
    }

    /// ApplyChangedOptions 0x005E1370: a resolution chosen and applied by the save (ApplyVideoSelections 0x005DEE10, from
    /// SaveToDragonAgeIni at 0x005E6B89, before the compare) is a changed ResolutionWidth (0x005E1E09): SetDisplayMode
    /// with the new size, windowed as the option says.
    #[test]
    fn apply_changed_options_0x005e1370_a_resolution_applied_by_the_save_sets_the_display_mode() {
        let mut o = shown();
        let at = o.resolutions().iter().position(|r| *r == (1280, 720)).unwrap();
        o.set(SCREEN_RES_INDEX, &at.to_string());
        o.commit_options_message();
        assert_eq!(o.take_display_change(), mode(1280, 720, true));
    }

    /// ApplyChangedOptions 0x005E1370: with the mode unchanged, a changed UseVSync (0x005E24EE) or AntialiasingLevel
    /// (0x005E239B) resets the device (slot 0xE0, 0x005E264D); a change of another option asks nothing of the display.
    #[test]
    fn apply_changed_options_0x005e1370_vsync_or_antialiasing_alone_resets_the_device() {
        for (option, value) in [("VideoOptions.UseVSync", "0"), ("VideoOptions.AntialiasingLevel", "4")] {
            let mut o = shown();
            o.set(option, value);
            o.commit_options_message();
            assert_eq!(o.take_display_change(), Some(DisplayChange::Reset), "{option}");
        }
        let mut o = shown();
        o.set("GameOptions.DifficultyLevel", "3");
        o.commit_options_message();
        assert_eq!(o.take_display_change(), None);
    }

    /// ApplyChangedOptions 0x005E1370: a mode change with the vsync changed too is SetDisplayMode only (0x005E2267 jumps
    /// past the reset's compares).
    #[test]
    fn apply_changed_options_0x005e1370_a_mode_change_takes_the_place_of_the_reset() {
        let mut o = shown();
        o.set("VideoOptions.FullScreen", "1");
        o.set("VideoOptions.UseVSync", "0");
        o.commit_options_message();
        assert_eq!(o.take_display_change(), mode(1920, 1200, false));
    }

    /// A save alone (the training modes' SetTrainingMode 0x00692E90 -> SaveToDragonAgeIni 0x005E6280) runs no
    /// ApplyChangedOptions: a FullScreen ticked on the screen asks nothing of the display.
    #[test]
    fn save_to_dragon_age_ini_0x005e6280_alone_asks_nothing_of_the_display() {
        let mut o = shown();
        o.set("VideoOptions.FullScreen", "1");
        o.commit();
        assert_eq!(o.take_display_change(), None);
    }

    /// The screen's Close (GUIOptions::Close 0x0072EC00 -> RevertAll 0x005E5F60) puts the kept options back and asks
    /// nothing of the display: a tick not OKed is gone.
    #[test]
    fn gui_options_close_0x0072ec00_drops_a_full_screen_tick_without_a_display_change() {
        let mut o = shown();
        o.set("VideoOptions.FullScreen", "1");
        o.revert();
        assert!(o.display_mode().windowed);
        assert_eq!(o.take_display_change(), None);
    }

    /// OnWindowMessage 0x00414970, Alt+Enter (0x00414E76): FullScreen set to whether it was 0 (SETZ 0x00414E9E), and its
    /// CommitOptionsMessage (vtable 0x00AE00EC) applies it: full screen from a window, a window from full screen.
    #[test]
    fn on_window_message_0x00414970_alt_enter_turns_full_screen_over_and_commits() {
        let mut o = shown();
        o.toggle_full_screen();
        o.commit_options_message();
        assert_eq!(o.take_display_change(), mode(1920, 1200, false));
        o.toggle_full_screen();
        o.commit_options_message();
        assert_eq!(o.take_display_change(), mode(1920, 1200, true));
    }

    /// InitializeGraphics 0x0040E4F0 (0x0040E588-0x0040E5B0): the start's mode is the options' FullScreen (+0x410),
    /// ResolutionWidth (+0x420) and ResolutionHeight (+0x430); FullScreen's start value is 1.
    #[test]
    fn initialize_graphics_0x0040e4f0_starts_in_the_options_mode() {
        let file = "[VideoOptions]\nResolutionWidth=1600\nResolutionHeight=900\nFullScreen=1\n";
        let o = Options::from_texts(Some(file), None);
        assert_eq!(
            o.display_mode(),
            DisplayMode {
                width: 1600,
                height: 900,
                windowed: false
            }
        );
        let o = Options::from_texts(Some("[VideoOptions]\nFullScreen=0\n"), None);
        assert_eq!(
            o.display_mode(),
            DisplayMode {
                width: 1024,
                height: 768,
                windowed: true
            }
        );
        assert!(!Options::from_texts(None, None).display_mode().windowed);
    }

    fn listed(width: u32, height: u32, bits: u16, hz: u32) -> ListedMode {
        ListedMode {
            width,
            height,
            bits,
            refresh_millihertz: hz * 1000,
        }
    }

    /// FindClosestDisplayResolution 0x00866250: an exact size of the format is taken.
    #[test]
    fn find_closest_display_resolution_0x00866250_takes_the_exact_size() {
        let modes = [
            listed(1280, 720, 32, 60),
            listed(1920, 1080, 32, 60),
            listed(1920, 1200, 32, 60),
        ];
        assert_eq!(full_screen_mode(&modes, (1920, 1080), None), Some(modes[1]));
    }

    /// FindClosestDisplayResolution 0x00866250 shall take, with no exact size listed, the mode of the least |dw| + |dh|,
    /// on a tie the first in the adapter's list (EnumerateAdapters 0x0086DC80 sorts it wider first, so the wider; only a
    /// strictly nearer one replaces it), passing over the modes of another format (0x008662E9).
    #[test]
    fn find_closest_display_resolution_0x00866250_least_distance_first_on_a_tie_same_format() {
        let modes = [
            listed(1600, 900, 16, 60),
            listed(1280, 720, 32, 60),
            listed(1920, 1080, 32, 60),
        ];
        assert_eq!(
            full_screen_mode(&modes, (1600, 900), None),
            Some(modes[2]),
            "a tie: the wider, first in the adapter's order"
        );
        assert_eq!(full_screen_mode(&modes, (1700, 1000), None), Some(modes[2]));
        assert_eq!(full_screen_mode(&[listed(800, 600, 16, 60)], (800, 600), None), None);
    }

    /// FindClosestDisplayResolution 0x00866250 starts from 100000 (0x0086627A): a mode that far is never taken.
    #[test]
    fn find_closest_display_resolution_0x00866250_takes_nothing_past_its_limit() {
        assert_eq!(full_screen_mode(&[listed(200_000, 600, 32, 60)], (1, 600), None), None);
    }

    /// EnumerateAdapters 0x0086DC80 shall keep no mode narrower than 800 or shorter than 600 (CD3DEnumeration's minWidth and
    /// minHeight, 0x0086D630), so a smaller size asked is given the nearest mode of at least that size.
    #[test]
    fn enumerate_adapters_0x0086dc80_lists_no_mode_under_800_by_600() {
        let modes = [
            listed(640, 480, 32, 60),
            listed(800, 600, 32, 60),
            listed(1024, 768, 32, 60),
        ];
        assert_eq!(full_screen_mode(&modes, (640, 480), None), Some(modes[1]));
        assert_eq!(full_screen_mode(&modes[..1], (640, 480), None), None);
    }

    /// FitCreationParametersToMode 0x00866E00 (0x008675CC-0x008675E7) shall take, of the chosen size's modes, the refresh
    /// nearest the desktop's (GetAdapterDisplayMode's, read at 0x00867536), on a tie the first in the adapter's list (the
    /// higher rate, EnumerateAdapters 0x0086DC80's order), an exact one ending the search; with none known, the size's first
    /// in that list.
    #[test]
    fn fit_creation_parameters_to_mode_0x00866e00_takes_the_refresh_nearest_the_desktops() {
        let modes = [
            listed(1920, 1080, 32, 60),
            listed(1920, 1080, 32, 120),
            listed(1920, 1080, 32, 144),
            listed(1280, 720, 32, 75),
        ];
        assert_eq!(
            full_screen_mode(&modes, (1920, 1080), Some(144_000)),
            Some(modes[2]),
            "exact"
        );
        assert_eq!(
            full_screen_mode(&modes, (1920, 1080), Some(75_000)),
            Some(modes[0]),
            "nearest of the size"
        );
        assert_eq!(
            full_screen_mode(&modes, (1920, 1080), Some(90_000)),
            Some(modes[1]),
            "a tie: the higher, first in the adapter's order"
        );
        assert_eq!(
            full_screen_mode(&modes, (1920, 1080), None),
            Some(modes[2]),
            "none known"
        );
    }

    /// HandleMessage_SetClientOptionMessage 0x005DE180 sets the live option and applies the audio options only (0x005DE283):
    /// the renderer's options (`g_ClientOptionsSaved`) are the ones kept, moved by OK (CopyToSaved 0x005E4880 at
    /// 0x005E7422) and not by a close.
    #[test]
    fn set_client_option_message_0x005de180_leaves_the_saved_video_options_until_ok() {
        let mut o = shown();
        o.set("VideoOptions.GraphicsDetailLevel", "0");
        assert_eq!(
            o.saved().number("VideoOptions.GraphicsDetailLevel"),
            3.0,
            "the constructor's 3 until OK"
        );
        o.revert();
        assert_eq!(o.saved().number("VideoOptions.GraphicsDetailLevel"), 3.0);
        o.set("VideoOptions.GraphicsDetailLevel", "0");
        o.commit_options_message();
        assert_eq!(o.saved().number("VideoOptions.GraphicsDetailLevel"), 0.0);
    }
}

#[cfg(test)]
// Contracts of the options as the scripts and the module meet them.
mod options_script_tests {
    use super::*;

    /// When the Options screen sets an option, a script's read of it shall give the new value at once, before any OK,
    /// while the options kept for the renderer still hold the old one; and when the screen closes without OK, the
    /// script's read shall give the kept value again. [GetAutoPauseCombatStatus 0x0065E520, GetGamePlotAssist
    /// 0x00666B10, GetShowSpecialMoveFloaties 0x00666340, GetGraphicsDetailLevel 0x00654CE0: each reads g_ClientOptions;
    /// HandleMessage_SetClientOptionMessage 0x005DE180; RevertAll 0x005E5F60]
    #[test]
    fn a_script_reads_an_option_as_the_screen_last_set_it() {
        let mut o = Options::from_texts(
            Some("[GameOptions]\nAutoPauseCombat=0\nPlotAssist=1\n[VideoOptions]\nGraphicsDetailLevel=3\n"),
            None,
        );
        o.backup();
        let kept = o.script_read();
        assert!(!kept.auto_pause_combat);
        o.set("GameOptions.AutoPauseCombat", "1");
        o.set("GameOptions.PlotAssist", "2");
        o.set("GameOptions.ShowSpecialMoveFloaties", "0");
        o.set("VideoOptions.GraphicsDetailLevel", "1");
        assert_eq!(
            o.script_read(),
            ScriptRead {
                graphics_detail_level: 1,
                auto_pause_combat: true,
                show_special_move_floaties: false,
                plot_assist: 2,
            },
            "seen before OK"
        );
        assert_eq!(
            o.saved().script_read(),
            kept,
            "the options kept for the renderer wait for OK"
        );
        o.revert();
        assert_eq!(o.script_read(), kept, "a close without OK puts the kept values back");
    }

    /// When the player gives OK on the Options screen while a module is loaded, the engine shall queue one
    /// OPTIONS_CHANGED event (96) to the module, the module its creator, to be heard at the next drain; a value set
    /// without OK shall queue none. [HandleMessage_CommitOptionsMessage 0x005E6B60: the type 0x60 at 0x005E6BFE,
    /// AddEventDeltaTime at 0x005E6C08]
    #[test]
    fn an_ok_on_the_options_screen_tells_the_module() {
        let mut w = World::default();
        let module = w.module();
        let mut o = Options::from_texts(None, None);
        let heard = |w: &World| -> Vec<(u32, i32, u32)> {
            w.pending_events()
                .into_iter()
                .filter(|(_, q)| q.event.kind == OPTIONS_CHANGED)
                .map(|(to, q)| (to, q.event.kind, q.event.creator))
                .collect()
        };
        o.set("GameOptions.DifficultyLevel", "2");
        if o.take_options_changed() {
            raise_options_changed(&mut w);
        }
        assert!(heard(&w).is_empty(), "a value set is no OK");
        o.commit_options_message();
        if o.take_options_changed() {
            raise_options_changed(&mut w);
        }
        assert_eq!(heard(&w), [(module, OPTIONS_CHANGED, module)]);
        assert!(!o.take_options_changed(), "one OK, one event");
    }

    /// Where DragonAge.ini lacks an option's key, the option shall hold the value the engine's options object is made
    /// with: no vsync, the medium texture pack, graphics detail 3. [CClientOptions::CClientOptions 0x005E7DD0: UseVSync
    /// registered false, TexturePack's 1 stored at 0x005EBA5D, GraphicsDetailLevel's 3 at 0x005EBE00]
    #[test]
    fn an_option_the_file_lacks_holds_the_constructors_value() {
        let o = Options::from_texts(None, None);
        assert!(!o.vsync());
        assert_eq!(o.texture_quality(), 1);
        assert_eq!(o.script_read().graphics_detail_level, 3);
    }
}
