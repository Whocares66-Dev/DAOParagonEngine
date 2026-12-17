//! Process overrides captured before the app initializes its plugins and startup resources.

use crate::render::enhancements::EnvOverrides;
use bevy::prelude::{Resource, Vec2, Vec3, World};
#[cfg(feature = "gui")]
use paragon_plugin::gui::UiScale;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// The engine's startup environment. Defaults give headless apps the same settings as an unset environment.
#[derive(Resource, Debug, Default, PartialEq)]
pub struct Settings {
    pub(crate) startup: Startup,
    pub(crate) diagnostics: Diagnostics,
    pub(crate) graphics: Graphics,
    pub(crate) gui: Gui,
    pub(crate) options_file: Option<PathBuf>,
    pub(crate) saves_dir: Option<PathBuf>,
    pub(crate) voice: Voice,
    pub(crate) sound_off: bool,
    pub(crate) no_character: bool,
    pub(crate) no_ground: bool,
    pub(crate) no_mods: bool,
    pub(crate) load_sync: bool,
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Startup {
    pub game: Option<PathBuf>,
    pub addins: Option<PathBuf>,
    pub load: Option<OsString>,
    pub new_game: Option<OsString>,
    pub follow: bool,
    pub window_size: Option<String>,
    pub camera: Option<[f32; 6]>,
    pub fov: Option<f32>,
    pub screenshot: Option<(String, f32)>,
    pub area_id: Option<i32>,
    pub position: Option<Vec2>,
    pub facing: Option<f32>,
    pub character: Option<String>,
    pub appearance: Option<i32>,
    pub walk: Option<String>,
    pub route: Option<[f32; 4]>,
    pub talk: Option<String>,
    pub move_order: Option<String>,
    #[cfg(feature = "remote")]
    pub remote_port: Option<u16>,
}

impl Startup {
    pub fn game_camera(&self) -> bool {
        self.load.is_some() || self.new_game.is_some() || self.follow
    }

    /// A launch for automation, not for a player at the window: the remote control is on (`PARAGON_REMOTE`) or one
    /// frame is captured and the app exits (`PARAGON_SCREENSHOT`). Its window is made without the system's focus and
    /// stays a window (app/window.rs's `background_window`), so an agent's instance never takes the focus from the
    /// application the person is using; a player's launch has neither switch and is focused as before.
    pub fn background(&self) -> bool {
        #[cfg(feature = "remote")]
        if self.remote_port.is_some() {
            return true;
        }
        self.screenshot.is_some()
    }
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Diagnostics {
    pub fps: bool,
    pub gpu: bool,
    pub log_json: Option<PathBuf>,
    pub order_check: bool,
    pub debug_camera: bool,
    pub anim_trace: bool,
    pub script_trace: bool,
    pub slice_profile: bool,
    pub trace_spans: bool,
    pub overlay: bool,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Graphics {
    pub enhancements: EnvOverrides,
    pub shadow_compute: Option<OsString>,
    pub gpu_cloth: Option<OsString>,
    pub gpu_vfx: Option<OsString>,
    pub no_occlusion_culling: bool,
    pub no_lightmaps: bool,
    pub no_sun_shadows: bool,
    pub ambient: Option<Vec3>,
    pub texture_cache_mb: Option<usize>,
    pub vfx_skip: Vec<String>,
    pub tree_baker: Option<PathBuf>,
}

impl Default for Graphics {
    fn default() -> Self {
        Self {
            enhancements: EnvOverrides::default(),
            shadow_compute: None,
            gpu_cloth: None,
            gpu_vfx: None,
            no_occlusion_culling: false,
            no_lightmaps: false,
            no_sun_shadows: false,
            ambient: None,
            texture_cache_mb: None,
            vfx_skip: Vec::new(),
            tree_baker: resolve_tree_baker(None, sibling_tree_baker().as_deref()),
        }
    }
}

/// Returns `<current_exe_dir>/spt_bake.exe` if present next to the running binary.
pub(crate) fn sibling_tree_baker() -> Option<PathBuf> {
    let candidate = std::env::current_exe().ok()?.parent()?.join("spt_bake.exe");
    candidate.is_file().then_some(candidate)
}

/// Resolves the SpeedTree baker path from an optional runtime override, falling back to a sibling
/// `spt_bake.exe` next to the running executable.
pub(crate) fn resolve_tree_baker(runtime_override: Option<&str>, sibling: Option<&Path>) -> Option<PathBuf> {
    runtime_override
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| sibling.map(Path::to_path_buf))
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Gui {
    pub movies: Option<String>,
    #[cfg(feature = "gui")]
    pub scale: Option<UiScale>,
    #[cfg(feature = "gui")]
    pub mask_dump: Option<PathBuf>,
    #[cfg(feature = "gui")]
    pub portrait_dump: Option<PathBuf>,
    #[cfg(feature = "gui")]
    pub click: Option<(f64, f64, f32)>,
    #[cfg(feature = "gui")]
    pub text: Option<String>,
    #[cfg(feature = "gui")]
    pub trace_mouse: bool,
    #[cfg(feature = "gui")]
    pub fake_loot: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(crate) enum Voice {
    #[default]
    Install,
    Off,
    Tone,
}

impl Settings {
    pub fn from_env() -> Self {
        Self::from_lookup(|key| std::env::var_os(key))
    }

    /// Borrow the app's snapshot, or the unset defaults for a standalone plugin or headless world.
    pub(crate) fn in_world(world: &World) -> &Self {
        static DEFAULT: std::sync::LazyLock<Settings> = std::sync::LazyLock::new(Settings::default);
        world.get_resource::<Self>().unwrap_or(&DEFAULT)
    }

    fn from_lookup(lookup: impl Fn(&str) -> Option<OsString>) -> Self {
        let present = |key| lookup(key).is_some();
        let text = |key: &str| lookup(key)?.into_string().ok();
        let path = |key| lookup(key).map(PathBuf::from);
        let ambient =
            lookup("PARAGON_AMBIENT").map(|raw| raw.to_str().and_then(float_list).map_or(Vec3::ZERO, Vec3::from_array));
        Self {
            startup: Startup {
                game: text("PARAGON_GAME").map(PathBuf::from),
                addins: path("PARAGON_ADDINS"),
                load: lookup("PARAGON_LOAD"),
                new_game: lookup("PARAGON_NEW_GAME"),
                follow: present("PARAGON_FOLLOW"),
                window_size: text("PARAGON_SIZE"),
                camera: text("PARAGON_CAMERA").as_deref().and_then(float_list),
                fov: text("PARAGON_FOV").and_then(|s| s.parse().ok()),
                screenshot: lookup("PARAGON_SCREENSHOT").map(|raw| {
                    let delay = text("PARAGON_SCREENSHOT_DELAY")
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(8.0);
                    (raw.into_string().unwrap_or_default(), delay)
                }),
                area_id: text("PARAGON_AREA_ID").and_then(|s| s.parse().ok()),
                position: text("PARAGON_START")
                    .as_deref()
                    .and_then(float_list)
                    .map(Vec2::from_array),
                facing: text("PARAGON_FACING").and_then(|s| s.trim().parse().ok()),
                character: text("PARAGON_CHARACTER"),
                appearance: text("PARAGON_APPEARANCE").and_then(|s| s.parse().ok()),
                walk: text("PARAGON_WALK"),
                route: text("PARAGON_ROUTE").as_deref().and_then(float_list),
                talk: text("PARAGON_TALK"),
                move_order: text("PARAGON_MOVE"),
                #[cfg(feature = "remote")]
                remote_port: text("PARAGON_REMOTE")
                    .map(|s| s.trim().parse().unwrap_or(bevy::remote::http::DEFAULT_PORT)),
            },
            diagnostics: Diagnostics {
                fps: present("PARAGON_FPS"),
                gpu: present("PARAGON_GPU"),
                log_json: path("PARAGON_LOG_JSON").filter(|p| !p.as_os_str().is_empty()),
                order_check: present("PARAGON_ORDER_CHECK"),
                debug_camera: present("PARAGON_DEBUG_CAMERA"),
                anim_trace: present("PARAGON_ANIM_TRACE"),
                script_trace: present("PARAGON_SCRIPT_TRACE"),
                slice_profile: present("PARAGON_SLICE_PROFILE"),
                trace_spans: present("PARAGON_TRACE_SPANS"),
                overlay: present("PARAGON_OVERLAY"),
            },
            graphics: Graphics {
                enhancements: EnvOverrides::from_lookup(text),
                shadow_compute: lookup("PARAGON_SHADOW_COMPUTE"),
                gpu_cloth: lookup("PARAGON_GPU_CLOTH"),
                gpu_vfx: lookup("PARAGON_GPU_VFX"),
                no_occlusion_culling: text("PARAGON_OCCLUSION_CULLING")
                    .is_some_and(|s| s == "0" || s.eq_ignore_ascii_case("false")),
                no_lightmaps: present("PARAGON_NO_LIGHTMAPS"),
                no_sun_shadows: present("PARAGON_NO_SUN_SHADOWS"),
                ambient,
                texture_cache_mb: text("PARAGON_TEXTURE_CACHE_MB").and_then(|s| s.trim().parse().ok()),
                vfx_skip: text("PARAGON_VFX_SKIP").map_or_else(Vec::new, |s| {
                    s.split(',')
                        .map(|name| name.trim().to_ascii_lowercase())
                        .filter(|s| !s.is_empty())
                        .collect()
                }),
                tree_baker: resolve_tree_baker(text("PARAGON_SPT_BAKE").as_deref(), sibling_tree_baker().as_deref()),
            },
            gui: Gui {
                movies: text("PARAGON_GUI"),
                #[cfg(feature = "gui")]
                scale: UiScale::parse_env(text("PARAGON_UI_SCALE").as_deref()),
                #[cfg(feature = "gui")]
                mask_dump: path("PARAGON_MASK_DUMP"),
                #[cfg(feature = "gui")]
                portrait_dump: path("PARAGON_PORTRAIT_DUMP"),
                #[cfg(feature = "gui")]
                click: text("PARAGON_GUI_CLICK").as_deref().and_then(gui_click),
                #[cfg(feature = "gui")]
                text: text("PARAGON_GUI_TEXT").map(|s| s.replace("\\r", "\r").replace("\\n", "\n")),
                #[cfg(feature = "gui")]
                trace_mouse: present("PARAGON_GUI_TRACE_MOUSE"),
                #[cfg(feature = "gui")]
                fake_loot: present("PARAGON_GUI_FAKE_LOOT"),
            },
            options_file: path("PARAGON_OPTIONS"),
            saves_dir: path("PARAGON_SAVES"),
            voice: Voice::parse(text("PARAGON_VOICE").as_deref()),
            sound_off: text("PARAGON_SOUND").as_deref() == Some("off"),
            no_character: present("PARAGON_NO_CHARACTER"),
            no_ground: present("PARAGON_NO_GROUND"),
            no_mods: lookup("PARAGON_NO_MODS").is_some_and(|raw| {
                !matches!(
                    raw.to_string_lossy().trim().to_ascii_lowercase().as_str(),
                    "0" | "false" | "off"
                )
            }),
            load_sync: present("PARAGON_LOAD_SYNC"),
        }
    }
}

impl Voice {
    pub(crate) fn parse(value: Option<&str>) -> Self {
        match value {
            Some("off") => Self::Off,
            Some("tone") => Self::Tone,
            _ => Self::Install,
        }
    }
}

fn float_list<const N: usize>(text: &str) -> Option<[f32; N]> {
    text.split(',')
        .filter_map(|s| s.trim().parse().ok())
        .collect::<Vec<_>>()
        .try_into()
        .ok()
}

#[cfg(feature = "gui")]
fn gui_click(text: &str) -> Option<(f64, f64, f32)> {
    let mut values = text.split(',').filter_map(|s| s.trim().parse::<f64>().ok());
    Some((values.next()?, values.next()?, values.next().unwrap_or(3.0) as f32))
}

pub(crate) fn unicode(value: Option<&OsStr>) -> Option<&str> {
    value.and_then(OsStr::to_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(values: &[(&str, &str)]) -> Settings {
        Settings::from_lookup(|key| {
            values
                .iter()
                .find_map(|&(name, value)| (name == key).then(|| value.into()))
        })
    }

    #[test]
    fn default_matches_an_unset_environment() {
        let default = Settings::default();
        assert_eq!(default, settings(&[]));
        assert!(!default.startup.game_camera());
        assert!(!default.startup.background(), "a player's launch takes the focus");
        assert!(default.startup.screenshot.is_none());
        assert!(!default.no_character);
        assert!(!default.no_ground);
        assert!(!default.sound_off);
        assert!(!default.graphics.no_occlusion_culling);
        assert!(matches!(default.voice, Voice::Install));
    }

    /// A launch for automation is one with the remote control on or a frame to capture: each alone makes it.
    #[test]
    fn a_launch_for_automation_is_the_remote_controls_or_a_captures() {
        assert!(settings(&[("PARAGON_SCREENSHOT", "frame.png")]).startup.background());
        #[cfg(feature = "remote")]
        assert!(settings(&[("PARAGON_REMOTE", "15791")]).startup.background());
        assert!(
            !settings(&[("PARAGON_LOAD", "Hero/Slot_4"), ("PARAGON_SIZE", "1280,720")])
                .startup
                .background()
        );
    }

    #[test]
    fn hdr_override_takes_precedence_over_the_legacy_switch() {
        use crate::render::hdr_output::HdrOutputPreference::{Auto, Off};
        let hdr = |vars: &[(&str, &str)]| settings(vars).graphics.enhancements.hdr_output;
        assert_eq!(hdr(&[]), None);
        assert_eq!(hdr(&[("PARAGON_MACOS_EDR", "1")]), Some(Auto));
        assert_eq!(hdr(&[("PARAGON_HDR_OUTPUT", " auto ")]), Some(Auto));
        assert_eq!(hdr(&[("PARAGON_HDR_OUTPUT", "bad")]), None);
        assert_eq!(
            hdr(&[("PARAGON_MACOS_EDR", "1"), ("PARAGON_HDR_OUTPUT", "OFF")]),
            Some(Off)
        );
    }

    #[test]
    fn parses_overrides_with_their_individual_presence_and_value_rules() {
        let settings = settings(&[
            ("PARAGON_LOAD", ""),
            ("PARAGON_FPS", "0"),
            ("PARAGON_FOV", "72.5"),
            ("PARAGON_CAMERA", "1,2,bad,3,4,5,6"),
            ("PARAGON_START", "1,2,3"),
            ("PARAGON_AMBIENT", "invalid"),
            ("PARAGON_SCREENSHOT", "frame.png"),
            ("PARAGON_SCREENSHOT_DELAY", "invalid"),
            ("PARAGON_LOG_JSON", ""),
            ("PARAGON_VFX_SKIP", " Smoke, ,GLOW "),
            ("PARAGON_OCCLUSION_CULLING", "FaLsE"),
            ("PARAGON_VOICE", "tone"),
            ("PARAGON_SOUND", "OFF"),
        ]);
        assert!(settings.startup.game_camera());
        assert!(settings.diagnostics.fps);
        assert_eq!(settings.startup.fov, Some(72.5));
        assert_eq!(settings.startup.camera, Some([1., 2., 3., 4., 5., 6.]));
        assert!(settings.startup.position.is_none());
        assert_eq!(settings.graphics.ambient, Some(Vec3::ZERO));
        assert_eq!(settings.startup.screenshot, Some(("frame.png".into(), 8.0)));
        assert!(settings.diagnostics.log_json.is_none());
        assert_eq!(settings.graphics.vfx_skip, ["smoke", "glow"]);
        assert!(settings.graphics.no_occlusion_culling);
        assert!(matches!(settings.voice, Voice::Tone));
        assert!(!settings.sound_off);
    }

    #[cfg(feature = "gui")]
    #[test]
    fn parses_scripted_gui_input_and_tooltip_once() {
        let settings = settings(&[("PARAGON_GUI_CLICK", "14, bad, 25"), ("PARAGON_GUI_TEXT", r"a\r\nb")]);
        assert_eq!(settings.gui.click, Some((14., 25., 3.)));
        assert_eq!(settings.gui.text.as_deref(), Some("a\r\nb"));
    }

    #[cfg(unix)]
    #[test]
    fn preserves_native_paths_and_presence_even_for_non_unicode_values() {
        use std::os::unix::ffi::OsStringExt;

        let value = OsString::from_vec(vec![0xff]);
        let settings = Settings::from_lookup(|key| match key {
            "PARAGON_LOAD" | "PARAGON_LOG_JSON" | "PARAGON_AMBIENT" | "PARAGON_GAME" => Some(value.clone()),
            _ => None,
        });
        assert!(settings.startup.game_camera());
        assert!(unicode(settings.startup.load.as_deref()).is_none());
        assert_eq!(settings.diagnostics.log_json, Some(value.into()));
        assert_eq!(settings.graphics.ambient, Some(Vec3::ZERO));
        assert!(settings.startup.game.is_none());
    }

    #[test]
    fn tree_baker_falls_back_to_sibling_path_when_runtime_env_unset_or_empty() {
        let sibling = Path::new("/built/spt_bake.exe");
        assert_eq!(resolve_tree_baker(None, Some(sibling)), Some(sibling.to_path_buf()));
        assert_eq!(resolve_tree_baker(Some(""), Some(sibling)), Some(sibling.to_path_buf()));
        assert_eq!(
            resolve_tree_baker(Some("/override/spt_bake.exe"), Some(sibling)),
            Some(PathBuf::from("/override/spt_bake.exe"))
        );
        assert_eq!(resolve_tree_baker(None, None), None);
    }
}
