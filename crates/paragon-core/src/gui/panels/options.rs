//! The game's options (issue #19): the values, their start values, the lists the screen offers and what the movie reads
//! and sets. Moved from the app's ui/options.rs (#392), which reads and writes the files; its head says where the
//! values come from.

mod ini;
mod labels;
mod paths;
mod startup;
mod video;

pub use ini::{parse, profile_value};
pub use labels::annotate;
pub use video::{DisplayChange, DisplayMode, ListedMode, full_screen_mode};

use self::ini::load_group_from_ini;
use crate::scripting::event_types::options_changed;
use crate::world::World;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};

static KEPT_GENERATION: AtomicU64 = AtomicU64::new(1);

fn next_kept_generation() -> u64 {
    KEPT_GENERATION.fetch_add(1, Ordering::Relaxed)
}

/// The values of every option as `Section.Key`.
pub type Values = BTreeMap<String, String>;

/// Values Paragon keeps in its own file beside the options the screen shows: the training modes seen (`ClientOptions`
/// +0x1C8, a bit word `SetTrainingMode` 0x00692E90 adds to), which the game saves into DragonAge.ini and Paragon, which
/// never writes that file, keeps here; `[Movies] FirstRun` (`ClientOptions` +0x540), which `GameModePregame::Enter`
/// (0x0064CB50, at 0x0064CCE2) clears and saves (`SaveToDragonAgeIni`); and the two languages, `Locale` (+0x118) and
/// `VOLanguage` (+0x140), which `EclipseGame::SetUpFileAliases` (0x0040F000) settles and saves
/// ([`Options::settle_languages`]).
const KEPT_EXTRA: &[&str] = &["GameOptions.CompletedTraining", "Movies.FirstRun", LOCALE, VO_LANGUAGE];

/// The text's language (`ClientOptions` +0x118, the option named `Locale` by `CClientOptions::CClientOptions`
/// 0x005E7DD0, which starts it empty: the constant 0x00ADEF14 assigned at 0x005E9256).
const LOCALE: &str = "GameOptions.Locale";

/// The voice's language (`ClientOptions` +0x140, the option named `VOLanguage` by the constructor, which starts it
/// empty).
const VO_LANGUAGE: &str = "GameOptions.VOLanguage";

/// The subtitles' option (`ClientOptions` +0x78, named `SubtitlesLevel` by the constructor).
const SUBTITLES_LEVEL: &str = "GameOptions.SubtitlesLevel";

/// The options the game keeps, with the values it starts with, by tab group (the movie's: Game 0, Online 1, Controls 2,
/// Audio 3, Video 4): what an option holds where the file lacks its key, and what Restore Defaults gives its tab. The
/// values are the ones `CClientOptions::CClientOptions` (0x005E7DD0) registers each option with, but the Online tab's,
/// which Paragon starts off on purpose (the constructor starts most of them on: Paragon has no online service to send
/// to), and `RevealPlotHelp`, which the constructor does not register.
const DEFAULTS: &[(i32, &str, &str)] = &[
    (0, "GameOptions.DifficultyLevel", "1"),
    (0, "GameOptions.PlotAssist", "1"),
    (0, SUBTITLES_LEVEL, "0"),
    (0, "GameOptions.ShowGore", "1"),
    (0, "GameOptions.ShowTutorials", "1"),
    (0, "GameOptions.AutoPauseCombat", "0"),
    (0, "GameOptions.AutoSave", "1"),
    (0, "GameOptions.AchievementDisplayTime", "5"),
    (0, "GameOptions.LootShimmer", "1"),
    (0, "GameOptions.ShowPartyDamageNumbers", "1"),
    (0, "GameOptions.ShowHostileDamageNumbers", "1"),
    (0, "GameOptions.ShowSpecialMoveFloaties", "1"),
    (0, "GameOptions.RevealPlotHelp", "0"),
    (0, "GameOptions.ScreenEdgePanning", "1"),
    (0, "GameOptions.RadialToggle", "0"),
    (0, "GameOptions.PotionOption", "1"),
    (1, "OnlineOptions.EnableOnlineTelemetry", "0"),
    (1, "OnlineOptions.AutoDownloadOldEntitlements", "0"),
    (1, "OnlineOptions.ScreenshotFilterOption", "0"),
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
    // Group 5: Movies (`CClientOptions::CClientOptions` 0x005E7DD0).
    // Paragon defaults `DisableIntroMovies` to `1` (skip logo movies on startup) unless `DragonAge.ini` sets `0`.
    (5, "Movies.DisableIntroMovies", "1"),
    (5, "Movies.FirstRun", "1"),
    (5, "Movies.0", "dragon_age_ea_logo.bik"),
    (5, "Movies.1", "dragon_age_main.bik"),
    (5, "Movies.2", ""),
    (5, "Movies.3", ""),
    (5, "Movies.4", ""),
    (5, "Movies.5", ""),
    (5, "Movies.6", ""),
    (5, "Movies.7", ""),
    (5, "Movies.8", ""),
    (5, "Movies.9", ""),
];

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
    /// Primary monitor physical size used to filter resolution choices (`paragon_types::display::resolution_choices`).
    display_size: Option<(u32, u32)>,
    /// Cached base resolution list for `display_size` (sorted ascending, unique); falls back to
    /// `paragon_types::display::PRESET_RESOLUTIONS` when empty.
    display_resolutions: Vec<(u32, u32)>,
    /// Anti-aliasing sample counts supported by the graphics adapter (sorted ascending, unique, always starting at `0`);
    /// falls back to built-in `[0, 2, 4, 8]` when empty.
    antialias_samples: Vec<i32>,
    /// The vsync as last applied (`g_useVSync` 0x00C1EB50): [`Options::vsync`].
    use_vsync: bool,
    /// The display change an OK asked for and the app has not yet applied ([`Options::take_display_change`]).
    display_change: Option<DisplayChange>,
    /// An OK was given and the module has not yet been told ([`Options::take_options_changed`]).
    options_changed: bool,
    /// Monotonic token bumped whenever [`Self::kept`] changes, so callers can cache [`Self::saved`].
    kept_generation: u64,
}

/// The module is told of an OK on the Options screen (`CClientOptions::HandleMessage_CommitOptionsMessage` 0x005E6B60,
/// after the save and `ApplyChangedOptions`): with a module (`GetModule` 0x005D4FC0, tested at 0x005E6BA2), an
/// OPTIONS_CHANGED event of the module's own making is queued to the module with no delay (`AddEventDeltaTime(0, 0,
/// module, module, 10, event)`, the call at 0x005E6C08), to be heard at the next drain: the module's script takes the
/// options the player kept from it (the campaign's sets the party's difficulty again). With no module (the start menu's
/// Options) nothing is queued.
pub fn raise_options_changed(world: &mut World) {
    let module = world.module();
    if world.get(module).is_none() {
        return;
    }
    let event = crate::scripting::events::EventData::from_creator(options_changed::KIND, module);
    world.add_event_now(module, event);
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

/// Where an option of the console's `AudioVideoOptions` is kept: its options screen has one Audio/Video tab
/// (`OPTION_GROUP_AUDIOVIDEO`, optionsmenu.gfx) for what `CClientOptions::CClientOptions` (0x005E7DD0) files on the PC in
/// three groups. Any other option is kept under its own name.
fn kept_name(option: &str) -> std::borrow::Cow<'_, str> {
    let Some(key) = option.strip_prefix("AudioVideoOptions.") else {
        return option.into();
    };
    let group = match key {
        "SubtitlesLevel" => "GameOptions",
        "Gamma" => "VideoOptions",
        _ => "AudioOptions",
    };
    format!("{group}.{key}").into()
}

/// An option's text in a set of values: the set's, else the start value.
fn option_text<'a>(values: &'a Values, option: &str) -> Option<&'a str> {
    values
        .get(option)
        .map(String::as_str)
        .or_else(|| DEFAULTS.iter().find(|d| d.1 == option).map(|d| d.2))
}

impl Options {
    /// The game's file and Paragon's kept changes over it, as the two files' texts (none for a file that is not there):
    /// the groups the exe reads one by one in `LoadGroupFromIni` (0x005DE2B0, `load_group_from_ini`).
    pub fn from_texts(game: Option<&str>, own: Option<&str>) -> Self {
        let game = game.map_or_default(load_group_from_ini);
        let mut values = game.clone();
        if let Some(own) = own {
            values.extend(load_group_from_ini(own));
        }
        let mut options = Self {
            game,
            kept: values.clone(),
            values,
            loaded: true,
            kept_generation: next_kept_generation(),
            ..Self::default()
        };
        // `LoadFromDragonAgeIni` sets the global from the option read (0x005E66A1).
        options.use_vsync = options.use_vsync_option();
        options
    }

    /// Monotonic generation bumped whenever the kept options (`saved()`) change.
    pub fn kept_generation(&self) -> u64 {
        self.kept_generation
    }

    /// The values are kept, and the changed keys are formatted as INI text (`ini_text`).
    /// The save (`SaveToDragonAgeIni` 0x005E6280) first applies the screen's choices (`apply_video_selections`).
    /// A save alone (the training modes', `SetTrainingMode` 0x00692E90) applies no changed option; OK is
    /// [`Self::commit_options_message`].
    pub fn commit(&mut self) -> String {
        self.apply_video_selections();
        let text = self.ini_text();
        self.kept = self.values.clone();
        self.kept_generation = next_kept_generation();
        text
    }

    /// Like [`Self::commit`], merging changed keys in-place into an existing `DragonAge.ini` text while preserving
    /// unrelated sections, keys, and comments, and advancing the on-disk baseline (`self.game`) to match.
    pub fn commit_into(&mut self, existing: Option<&str>) -> String {
        self.apply_video_selections();
        let text = self.merge_into_ini(existing);
        self.game = self.values.clone();
        self.kept = self.values.clone();
        self.kept_generation = next_kept_generation();
        text
    }

    /// The options as last kept (`g_ClientOptionsSaved`, which `CopyToSaved` 0x005E4880 fills at the screen's show and
    /// at an OK, 0x005E7422): what the engine runs on for the options only an OK applies. A value set on the screen
    /// (`HandleMessage_SetClientOptionMessage` 0x005DE180) changes the live option and applies the audio options only
    /// (`ApplyAudioOptions` 0x005DDA30, called at 0x005DE283); the video options reach the renderer through
    /// `ApplyChangedOptions` (0x005E1370) at OK, against this copy, so a renderer that reads them each frame reads them
    /// here.
    pub fn saved(&self) -> Self {
        Self {
            values: self.kept.clone(),
            ..self.clone()
        }
    }

    /// `CClientOptions::HandleMessage_CommitOptionsMessage` (0x005E6B60), the screen's OK and Alt+Enter's message: the
    /// save (`SaveToDragonAgeIni` 0x005E6280, called at 0x005E6B89, which applies the screen's choices), then
    /// `ApplyChangedOptions` (0x005E1370, called at 0x005E6B90) against the options as last kept, whose display part is
    /// [`Self::changed_display`] (the change it asks for is held for the app, [`Self::take_display_change`]), then
    /// `CopyToSaved(false)` (0x005E4880, called at 0x005E7422: the values kept). The host calls
    /// [`raise_options_changed`] after applying these values.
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
        self.kept_generation = next_kept_generation();
        text
    }

    /// Like [`Self::commit_options_message`], merging changed keys in-place into an existing `DragonAge.ini` text
    /// while preserving unrelated sections, keys, and comments, and advancing the on-disk baseline (`self.game`).
    pub fn commit_options_message_into(&mut self, existing: Option<&str>) -> String {
        self.apply_video_selections();
        let text = self.merge_into_ini(existing);
        if let Some(change) = self.changed_display() {
            self.display_change = Some(change);
        }
        self.options_changed = true;
        self.game = self.values.clone();
        self.kept = self.values.clone();
        self.kept_generation = next_kept_generation();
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

    pub fn loaded(&self) -> bool {
        self.loaded
    }

    /// An option's text: the file's, else the start value.
    fn text(&self, option: &str) -> Option<&str> {
        option_text(&self.values, option)
    }

    /// An option as a number (0 where it is none).
    pub fn number(&self, option: &str) -> f32 {
        self.text(option).and_then(|t| t.parse().ok()).unwrap_or(0.0)
    }

    /// `SetClientOptionMessage <option> <value>`. A choice from a list (`SCREEN_RES_INDEX`, `ANTIALIAS_INDEX`) is held
    /// as the screen's value, and made the options by OK (`apply_video_selections`).
    pub fn set(&mut self, option: &str, value: &str) {
        self.values
            .insert(kept_name(option).into_owned(), value.trim().to_owned());
    }

    /// The screen's show (`GUIOptions::OnShow` 0x0072EBE0): the live values copied into the backup that a close puts
    /// back, then the choices' lists built again (`CopyToSaved` 0x005E4880 with `true`, so `build_resolution_choices`).
    /// The copy is of the six groups' options (0x005E4880's loop over +0x570), which the choices are not among, so the
    /// choices are dropped before the copy here, where they share the values.
    pub fn backup(&mut self) {
        self.build_resolution_choices();
        self.kept = self.values.clone();
        self.kept_generation = next_kept_generation();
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
        // `CClientOptions::CopyTabFrom` (0x005E49C0): restoring the video tab refreshes resolution and AA choices so
        // pending `ScreenResIndex` / `AntialiasIndex` selections do not remain stale or override restored defaults.
        if group == 4 {
            self.build_resolution_choices();
        }
    }

    /// The subtitles' start value, for Restore Defaults of the console's Audio/Video tab, which has them: the PC's are of
    /// the Game tab ([`Self::restore`] 0).
    pub fn restore_subtitles(&mut self) {
        if let Some((_, option, value)) = DEFAULTS.iter().find(|d| d.1 == SUBTITLES_LEVEL) {
            self.values.insert((*option).to_owned(), (*value).to_owned());
        }
    }

    pub fn difficulty(&self) -> i32 {
        self.number("GameOptions.DifficultyLevel") as i32
    }

    /// The options the floaties read, the damage numbers and the subtitles live. PlotAssist as last kept: the plot
    /// markers change only at OK (`ApplyChangedOptions` 0x005E1370 has every object `UpdatePlotMarker` where PlotAssist
    /// changed against the saved options), so a control moved and cancelled leaves them as they were.
    pub fn floaty_choices(&self) -> crate::gui::floaty::Choices {
        let on = |values: &Values, key: &str| option_text(values, &format!("GameOptions.{key}")) != Some("0");
        crate::gui::floaty::Choices {
            party_numbers: on(&self.values, "ShowPartyDamageNumbers"),
            hostile_numbers: on(&self.values, "ShowHostileDamageNumbers"),
            plot_assist: on(&self.kept, "PlotAssist"),
            subtitles: self.subtitles(),
        }
    }
}

#[cfg(test)]
mod tests;
