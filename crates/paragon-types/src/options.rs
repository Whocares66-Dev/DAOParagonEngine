//! Shared built-in Paragon option descriptors, labels, tooltips, and value types.
//!
//! Single source of truth consumed by both the in-game Paragon options tab (`paragon-engine`)
//! and the standalone desktop launcher (`paragon-launcher`) so labels, hovertext tooltips,
//! choice presets, defaults, and INI keys never drift or duplicate.

// ---------------------------------------------------------------------------
// Built-in mod IDs & INI section headers
// ---------------------------------------------------------------------------

/// Mod ID used to register and persist Paragon's built-in Gameplay options (`[Gameplay]` in `paragon.ini`).
pub const GAMEPLAY_MOD_ID: &str = "paragon_gameplay";
/// Mod ID used to register and persist Paragon's built-in UI options (`[UI]` in `paragon.ini`).
pub const UI_MOD_ID: &str = "paragon_ui";
/// Mod ID used to register and persist Paragon's built-in Debug options (`[Debug]` in `paragon.ini`).
pub const DEBUG_MOD_ID: &str = "paragon_debug";
/// Mod ID used to register and persist Paragon's built-in Graphics enhancements (`[Graphics]` in `paragon.ini`).
pub const GRAPHICS_MOD_ID: &str = "paragon_graphics";

// ---------------------------------------------------------------------------
// Section titles (English keys into `crate::i18n`)
// ---------------------------------------------------------------------------

pub const SECTION_GAMEPLAY: &str = "Gameplay";
pub const SECTION_INTERFACE: &str = "Interface";
pub const SECTION_DEBUG: &str = "Debug";
pub const SECTION_GRAPHICS: &str = "Graphics";

pub const SECTION_SCREEN: &str = "Screen";
pub const SECTION_DETAIL: &str = "Detail";
pub const SECTION_AUDIO: &str = "Audio";
pub const SECTION_LANGUAGE: &str = "Language";

// ---------------------------------------------------------------------------
// INI option keys
// ---------------------------------------------------------------------------

/// Option key for automatic combat tactics on the controlled character (`[Gameplay]`).
pub const KEY_CONTROLLED_TACTICS: &str = "ControlledCharacterTactics";
/// Option key for dynamic detailed stat, ability, and item breakdowns in tooltips (`[Gameplay]`).
pub const KEY_DETAILED_STATS: &str = "DetailedStats";
/// Option key for tap-to-toggle object highlighting (`[Gameplay]`).
pub const KEY_TAP_TO_HIGHLIGHT: &str = "TapToHighlight";

/// Vanilla client option key (`[Movies] DisableIntroMovies` in `DragonAge.ini`, on by default) exposed on the
/// Paragon tab under **Interface → Skip intro movies** (above **UI Scale**).
pub const KEY_DISABLE_INTRO_MOVIES: &str = "Movies.DisableIntroMovies";
/// Option key for the resolution-independent UI scale preset (`[UI]`).
pub const KEY_UI_SCALE: &str = "ui_scale";
/// Option key for the independent PC font scale multiplier (`0.85x`–`1.5x`, default `1.0x`, `[UI]`).
pub const KEY_FONT_SCALE: &str = "font_scale";

/// Option key for toggling the performance stats overlay HUD (`[Debug]`).
pub const KEY_SHOW_STATS: &str = "ShowStats";
/// Option key for enabling the interactive developer console (`~`, `[Debug]`).
pub const KEY_ENABLE_CONSOLE: &str = "EnableConsole";

/// Option key for post-process SMAA anti-aliasing (`[Graphics]`).
pub const KEY_SMAA: &str = "EnhancedSmaa";
/// Display HDR output preference (`[Graphics]`).
pub const KEY_HDR_OUTPUT: &str = "HdrOutput";
/// Option key for Paragon's optical camera lens flare (`[Graphics]`).
pub const KEY_LENS_FLARE: &str = "LensFlare";
/// Option key for Paragon's real-time dynamic shadows (`[Graphics]`).
pub const KEY_REALTIME_SHADOWS: &str = "RealtimeShadows";
/// Option key for distant outdoor volumetric fog and subtle far softening (`[Graphics]`).
pub const KEY_DISTANT_FOG: &str = "DistantFog";
/// Option key for the unified distance-based LOD multiplier (`[Graphics]`).
pub const KEY_LOD_DISTANCE: &str = "LodDistance";
/// Option key for screen-space ambient occlusion (XeGTAO, `[Graphics]`).
pub const KEY_AO: &str = "EnhancedAo";
/// Option key for HDR bloom mode (`[Graphics]`).
pub const KEY_BLOOM: &str = "EnhancedBloom";
/// Option key for post-process AMD FidelityFX Contrast-Adaptive Sharpening (CAS, `[Graphics]`).
pub const KEY_SHARPENING: &str = "EnhancedSharpening";
/// Option key for upscaling (Apple MetalFX on macOS, AMD FSR 3.1 on Vulkan, `[Graphics]`).
pub const KEY_UPSCALING: &str = "Upscaling";

/// Startup option key for bindless material rendering (`[Launcher]`).
pub const KEY_BINDLESS: &str = "Bindless";
/// Startup option key for frame-rate cap (`[Launcher]`).
pub const KEY_FPS_LIMIT: &str = "FpsLimit";
/// Option key for how full screen covers the display (`[Launcher]`): borderless, or exclusive when `false`.
pub const KEY_BORDERLESS: &str = "BorderlessFullScreen";

// ---------------------------------------------------------------------------
// Canonical option labels & tooltips (English keys into `crate::i18n`)
// ---------------------------------------------------------------------------

/// Label and hovertext pair shared between the in-game Options menu and the launcher.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OptionMeta {
    pub label: &'static str,
    pub tooltip: &'static str,
}

// Gameplay
pub const META_CONTROLLED_TACTICS: OptionMeta = OptionMeta {
    label: "Controlled character tactics",
    tooltip: "Run tactics automatically for the controlled character.",
};
pub const META_DETAILED_STATS: OptionMeta = OptionMeta {
    label: "Detailed stats",
    tooltip: "Show in-depth breakdowns of attributes, talents, etc.",
};
pub const META_TAP_TO_HIGHLIGHT: OptionMeta = OptionMeta {
    label: "Tap to highlight",
    tooltip: "Tap the highlight key to toggle object highlights. Holding still works as before.",
};

// Interface
pub const META_SKIP_INTRO_MOVIES: OptionMeta = OptionMeta {
    label: "Skip intro movies",
    tooltip: "Skip the EA and BioWare logo movies before the Start Menu.",
};
pub const META_UI_SCALE: OptionMeta = OptionMeta {
    label: "UI Scale",
    tooltip: "Keep the interface the same visual size regardless of game resolution.",
};
pub const META_FONT_SCALE: OptionMeta = OptionMeta {
    label: "Font Scale",
    tooltip: "Multiply text size across PC menus, tooltips, journal, and dialogue independently of UI scale.",
};

// Debug
pub const META_SHOW_STATS: OptionMeta = OptionMeta {
    label: "Show stats",
    tooltip: "Show performance stats, e.g. FPS",
};
pub const META_ENABLE_CONSOLE: OptionMeta = OptionMeta {
    label: "Enable console commands",
    tooltip: "Open the developer console with ~ (tilde) to run console commands",
};

// Graphics
pub const META_SMAA: OptionMeta = OptionMeta {
    label: "SMAA anti-aliasing",
    tooltip: "Smooths jagged edges on foliage and geometry.",
};
pub const META_HDR_OUTPUT: OptionMeta = OptionMeta {
    label: "HDR",
    tooltip: "Use HDR when the current display supports it.",
};
pub const META_LENS_FLARE: OptionMeta = OptionMeta {
    label: "Lens flare",
    tooltip: "Optical sun glare, halos, and bokeh.",
};
pub const META_REALTIME_SHADOWS: OptionMeta = OptionMeta {
    label: "Real-time shadows",
    tooltip: "Dynamic sun and point-light shadows across terrain, foliage, and buildings.",
};
pub const META_DISTANT_FOG: OptionMeta = OptionMeta {
    label: "Distant fog",
    tooltip: "Shadowed 3D volumetric mist and subtle far softening outdoors.",
};
pub const META_LOD_DISTANCE: OptionMeta = OptionMeta {
    label: "LOD distance",
    tooltip: "Draw distance for full-detail models and trees.",
};
pub const META_AO: OptionMeta = OptionMeta {
    label: "Ambient occlusion",
    tooltip: "Contact shadows in corners and crevices.",
};
pub const META_BLOOM: OptionMeta = OptionMeta {
    label: "Bloom",
    tooltip: "Glow around bright lights and effects.",
};
pub const META_SHARPENING: OptionMeta = OptionMeta {
    label: "Sharpening",
    tooltip: "Contrast-adaptive sharpening (CAS) for crisper texture detail.",
};
pub const LABEL_UPSCALING: &str = "Upscaling";
pub const TOOLTIP_UPSCALING_METALFX: &str = "Apple MetalFX upscaling. Overrides anti-aliasing options.";
pub const TOOLTIP_UPSCALING_FSR3: &str = "AMD FSR 3.1 upscaling. Overrides anti-aliasing and sharpening options.";
pub const TOOLTIP_UPSCALING_GENERIC: &str = "Hardware-accelerated upscaling.";

/// Returns the platform-appropriate hovertext for the **Upscaling** option.
pub const fn platform_upscaling_tooltip() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        TOOLTIP_UPSCALING_METALFX
    }
    #[cfg(any(target_os = "windows", target_os = "linux"))]
    {
        TOOLTIP_UPSCALING_FSR3
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        TOOLTIP_UPSCALING_GENERIC
    }
}

pub const META_BINDLESS: OptionMeta = OptionMeta {
    label: "Bindless rendering",
    tooltip: "Auto disables bindless rendering on AMD Vulkan GPUs to avoid crashes. Enabled requires GPU support.",
};

// Display & Audio
pub const META_LANGUAGE: OptionMeta = OptionMeta {
    label: "Language",
    tooltip: "Select the language used by the game and launcher.",
};
pub const META_RESOLUTION: OptionMeta = OptionMeta {
    label: "Resolution",
    tooltip: "Set the display resolution.",
};
pub const META_FULL_SCREEN: OptionMeta = OptionMeta {
    label: "Full Screen",
    tooltip: "Run the game in full screen mode instead of a window.",
};
pub const META_BORDERLESS: OptionMeta = OptionMeta {
    label: "Borderless Full Screen",
    tooltip: "Cover the display with a borderless window. Turn off for exclusive full screen.",
};
pub const META_VSYNC: OptionMeta = OptionMeta {
    label: "V-Sync",
    tooltip: "Synchronize frame presentation with your display refresh rate to prevent screen tearing.",
};
pub const META_FPS_LIMIT: OptionMeta = OptionMeta {
    label: "FPS Limit",
    tooltip: "Cap frame rate without relying on V-Sync (30–120 FPS).",
};
pub const META_GRAPHICS_DETAIL: OptionMeta = OptionMeta {
    label: "Graphics Detail",
    tooltip: "Adjust overall graphics and shader quality.",
};
pub const META_MSAA: OptionMeta = OptionMeta {
    label: "Anti-Aliasing",
    tooltip: "Smooth jagged edges using multisample anti-aliasing (MSAA).",
};
pub const META_TEXTURE_DETAIL: OptionMeta = OptionMeta {
    label: "Texture Detail",
    tooltip: "Adjust world and character texture resolution.",
};
pub const META_SOUND: OptionMeta = OptionMeta {
    label: "Sound",
    tooltip: "Enable or disable all game audio.",
};

// ---------------------------------------------------------------------------
// Choice value enums shared across engine and launcher
// ---------------------------------------------------------------------------

macro_rules! impl_choice_mode {
    (
        $ty:ident,
        default = $default:ident,
        choices = [ $( $idx:literal => $variant:ident ),+ $(,)? ],
        env = [ $( $pat:pat => $env_variant:ident ),+ $(,)? ]
    ) => {
        impl $ty {
            pub const fn from_choice(index: usize) -> Self {
                match index {
                    $( $idx => Self::$variant, )+
                    _ => Self::$default,
                }
            }

            pub const fn to_choice(self) -> usize {
                match self {
                    $( Self::$variant => $idx, )+
                }
            }

            pub fn parse_env(value: &str) -> Option<Self> {
                match value.trim().to_ascii_lowercase().as_str() {
                    $( $pat => Some(Self::$env_variant), )+
                    _ => None,
                }
            }
        }
    };
}

/// Unified distance-based level-of-detail multiplier for SpeedTree foliage, creatures, and exterior
/// chunk-tile static models (`[Graphics] LodDistance`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ecs", derive(bevy_reflect::Reflect))]
pub enum LodDistanceMode {
    /// Vanilla 1× LOD transition distances.
    X1,
    /// 2× vanilla LOD transition distances (default).
    #[default]
    X2,
    /// 4× vanilla LOD transition distances.
    X4,
    /// 8× vanilla LOD transition distances.
    X8,
    /// Infinite LOD distance (always keep maximum detail everywhere).
    Max,
}

impl_choice_mode!(
    LodDistanceMode,
    default = X2,
    choices = [0 => X1, 1 => X2, 2 => X4, 3 => X8, 4 => Max],
    env = [
        "1" | "1x" => X1,
        "2" | "2x" => X2,
        "4" | "4x" => X4,
        "8" | "8x" => X8,
        "0" | "max" | "off" | "unlimited" => Max,
    ]
);

impl LodDistanceMode {
    pub const ALL: [Self; 5] = [Self::X1, Self::X2, Self::X4, Self::X8, Self::Max];
    pub const LABELS: [&'static str; 5] = ["1x", "2x", "4x", "8x", "Max"];

    pub const fn label(self) -> &'static str {
        Self::LABELS[self.to_choice()]
    }

    pub fn from_ini(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "0" | "1x" => Some(Self::X1),
            "1" | "2x" => Some(Self::X2),
            "2" | "4x" => Some(Self::X4),
            "3" | "8x" => Some(Self::X8),
            "4" | "max" | "unlimited" => Some(Self::Max),
            _ => None,
        }
    }

    /// Distance multiplier applied to vanilla LOD transition distances, or `None` for [`Self::Max`].
    pub const fn multiplier(self) -> Option<f32> {
        match self {
            Self::X1 => Some(1.0),
            Self::X2 => Some(2.0),
            Self::X4 => Some(4.0),
            Self::X8 => Some(8.0),
            Self::Max => None,
        }
    }

    /// 3-cascade directional sun shadow far bounds (metres) paired with this draw-distance tier.
    pub const fn shadow_cascade_bounds(self) -> [f32; 3] {
        match self {
            Self::X1 => [14.0, 42.0, 105.0],
            Self::X2 => [16.0, 52.0, 140.0],
            Self::X4 => [18.0, 65.0, 185.0],
            Self::X8 => [20.0, 78.0, 230.0],
            Self::Max => [22.0, 90.0, 270.0],
        }
    }
}

/// Screen-space ambient occlusion (XeGTAO) strength and radius preset (`[Graphics] EnhancedAo`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ecs", derive(bevy_reflect::Reflect))]
pub enum AoMode {
    /// Disabled (vanilla lighting without screen-space ambient occlusion).
    Off,
    /// Subtle grounding in tight corners and beneath characters.
    Low,
    /// Balanced natural contact shadows and architectural depth.
    #[default]
    Medium,
    /// Pronounced crevice occlusion with wider reach.
    High,
}

impl_choice_mode!(
    AoMode,
    default = Medium,
    choices = [0 => Off, 1 => Low, 2 => Medium, 3 => High],
    env = [
        "0" | "off" | "false" | "vanilla" => Off,
        "1" | "low" => Low,
        "2" | "on" | "true" | "medium" | "med" => Medium,
        "3" | "high" => High,
    ]
);

impl AoMode {
    pub const ALL: [Self; 4] = [Self::Off, Self::Low, Self::Medium, Self::High];
    pub const LABELS: [&'static str; 4] = ["Off", "Low", "Medium", "High"];

    pub const fn label(self) -> &'static str {
        Self::LABELS[self.to_choice()]
    }

    pub fn from_ini(raw: &str) -> Option<Self> {
        Self::parse_env(raw)
    }

    /// `(strength_exponent, world_radius_meters)` for the XeGTAO trace pass, or `None` when disabled.
    pub const fn params(self) -> Option<(f32, f32)> {
        match self {
            Self::Off => None,
            Self::Low => Some((0.45, 0.65)),
            Self::Medium => Some((0.75, 0.85)),
            Self::High => Some((1.05, 1.10)),
        }
    }
}

/// Bloom implementation active on the main 3D camera (`[Graphics] EnhancedBloom`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ecs", derive(bevy_reflect::Reflect))]
pub enum BloomMode {
    /// DAO's original 7-tap `DABloom` pass.
    Vanilla,
    /// Bevy's physically energy-conserving mipchain HDR bloom.
    #[default]
    Natural,
    /// Bevy's thresholded additive HDR bloom affecting only bright emissives and highlights.
    Highlights,
}

impl_choice_mode!(
    BloomMode,
    default = Natural,
    choices = [0 => Vanilla, 1 => Natural, 2 => Highlights],
    env = [
        "0" | "off" | "false" | "vanilla" => Vanilla,
        "1" | "on" | "true" | "natural" => Natural,
        "2" | "highlights" | "hdr" | "additive" => Highlights,
    ]
);

impl BloomMode {
    pub const ALL: [Self; 3] = [Self::Vanilla, Self::Natural, Self::Highlights];
    pub const LABELS: [&'static str; 3] = ["Vanilla", "Natural", "Highlights"];

    pub const fn label(self) -> &'static str {
        Self::LABELS[self.to_choice()]
    }

    pub fn from_ini(raw: &str) -> Option<Self> {
        Self::parse_env(raw)
    }
}

/// AMD FidelityFX Contrast-Adaptive Sharpening (CAS) preset (`[Graphics] EnhancedSharpening`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ecs", derive(bevy_reflect::Reflect))]
pub enum SharpeningMode {
    /// Disabled.
    Off,
    /// Gentle texture crispness (`0.35`, denoised) without ringing.
    #[default]
    Subtle,
    /// Stronger edge and texture crispness (`0.65`, denoised).
    Crisp,
}

impl_choice_mode!(
    SharpeningMode,
    default = Subtle,
    choices = [0 => Off, 1 => Subtle, 2 => Crisp],
    env = [
        "0" | "off" | "false" | "vanilla" => Off,
        "1" | "on" | "true" | "subtle" | "low" => Subtle,
        "2" | "crisp" | "high" => Crisp,
    ]
);

impl SharpeningMode {
    pub const ALL: [Self; 3] = [Self::Off, Self::Subtle, Self::Crisp];
    pub const LABELS: [&'static str; 3] = ["Off", "Subtle", "Crisp"];

    pub const fn label(self) -> &'static str {
        Self::LABELS[self.to_choice()]
    }

    pub fn from_ini(raw: &str) -> Option<Self> {
        Self::parse_env(raw)
    }

    /// Matching sharpness for FSR 3.1's built-in RCAS pass (`0.0..=1.0`), or `None` when disabled.
    pub const fn fsr3_sharpness(self) -> Option<f32> {
        match self {
            Self::Off => None,
            Self::Subtle => Some(0.35),
            Self::Crisp => Some(0.75),
        }
    }
}

/// User-facing Upscaling mode exposed in Paragon Graphics options and `PARAGON_UPSCALING` (`[Graphics] Upscaling`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ecs", derive(bevy_reflect::Reflect))]
pub enum SuperResolutionMode {
    /// Disabled (uses vanilla MSAA + SMAA).
    #[default]
    Off,
    /// 1x per axis (100% native resolution temporal anti-aliasing).
    X1,
    /// 1.5x per axis (~67% internal render resolution).
    X1_5,
    /// 2x per axis (50% internal render resolution).
    X2,
}

impl SuperResolutionMode {
    pub const ALL: [Self; 4] = [Self::Off, Self::X1, Self::X1_5, Self::X2];
    pub const LABELS: [&'static str; 4] = ["Off", "1x", "1.5x", "2x"];

    pub const fn from_choice(index: usize) -> Self {
        match index {
            1 => Self::X1,
            2 => Self::X1_5,
            3 => Self::X2,
            _ => Self::Off,
        }
    }

    pub const fn to_choice(self) -> usize {
        match self {
            Self::Off => 0,
            Self::X1 => 1,
            Self::X1_5 => 2,
            Self::X2 => 3,
        }
    }

    pub const fn label(self) -> &'static str {
        Self::LABELS[self.to_choice()]
    }

    pub fn parse_env(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "0" | "off" | "false" | "none" => Some(Self::Off),
            "1" | "1x" | "on" | "true" | "native" => Some(Self::X1),
            "1.5" | "1.5x" | "quality" => Some(Self::X1_5),
            "2" | "2x" | "performance" => Some(Self::X2),
            _ => None,
        }
    }

    pub fn from_ini(raw: &str) -> Option<Self> {
        // Also support choice indices `2` -> X1_5 and `3` -> X2 when written as integers,
        // while keeping `1x`/`1.5x`/`2x` unambiguous.
        match raw.trim().to_ascii_lowercase().as_str() {
            "0" | "off" | "false" | "none" => Some(Self::Off),
            "1" | "1x" | "on" | "true" | "native" => Some(Self::X1),
            "1.5" | "1.5x" | "quality" => Some(Self::X1_5),
            "2" | "2x" | "3" | "performance" => Some(Self::X2),
            _ => None,
        }
    }

    pub const fn is_active(self) -> bool {
        !matches!(self, Self::Off)
    }
}

/// Resolution-independent UI scale preset (`[UI] ui_scale`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum UiScalePreset {
    P75,
    P85,
    #[default]
    P100,
    P115,
    P125,
}

impl UiScalePreset {
    pub const ALL: [Self; 5] = [Self::P75, Self::P85, Self::P100, Self::P115, Self::P125];
    pub const LABELS: [&'static str; 5] = ["75%", "85%", "100%", "115%", "125%"];
    pub const DEFAULT_INDEX: usize = 2;

    pub const fn from_choice(index: usize) -> Self {
        match index {
            0 => Self::P75,
            1 => Self::P85,
            2 => Self::P100,
            3 => Self::P115,
            4 => Self::P125,
            _ => Self::P100,
        }
    }

    pub const fn to_choice(self) -> usize {
        match self {
            Self::P75 => 0,
            Self::P85 => 1,
            Self::P100 => 2,
            Self::P115 => 3,
            Self::P125 => 4,
        }
    }

    pub const fn label(self) -> &'static str {
        Self::LABELS[self.to_choice()]
    }

    pub const fn factor(self) -> f64 {
        match self {
            Self::P75 => 0.75,
            Self::P85 => 0.85,
            Self::P100 => 1.0,
            Self::P115 => 1.15,
            Self::P125 => 1.25,
        }
    }

    pub fn from_ini(raw: &str) -> Option<Self> {
        let lower = raw.trim().to_ascii_lowercase();
        match lower.as_str() {
            "0" | "75%" => Some(Self::P75),
            "1" | "85%" => Some(Self::P85),
            "2" | "100%" => Some(Self::P100),
            "3" | "115%" => Some(Self::P115),
            "4" | "125%" => Some(Self::P125),
            _ if lower.contains("75%") => Some(Self::P75),
            _ if lower.contains("85%") => Some(Self::P85),
            _ if lower.contains("100%") => Some(Self::P100),
            _ if lower.contains("115%") => Some(Self::P115),
            _ if lower.contains("125%") => Some(Self::P125),
            _ => None,
        }
    }
}

/// Independent PC font scale preset (`[UI] font_scale`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FontScalePreset {
    X085,
    #[default]
    X100,
    X115,
    X125,
    X150,
}

impl FontScalePreset {
    pub const ALL: [Self; 5] = [Self::X085, Self::X100, Self::X115, Self::X125, Self::X150];
    pub const LABELS: [&'static str; 5] = ["0.85x", "1.0x", "1.15x", "1.25x", "1.5x"];
    pub const DEFAULT_INDEX: usize = 1;

    pub const fn from_choice(index: usize) -> Self {
        match index {
            0 => Self::X085,
            1 => Self::X100,
            2 => Self::X115,
            3 => Self::X125,
            4 => Self::X150,
            _ => Self::X100,
        }
    }

    pub const fn to_choice(self) -> usize {
        match self {
            Self::X085 => 0,
            Self::X100 => 1,
            Self::X115 => 2,
            Self::X125 => 3,
            Self::X150 => 4,
        }
    }

    pub const fn label(self) -> &'static str {
        Self::LABELS[self.to_choice()]
    }

    pub const fn percent(self) -> u16 {
        match self {
            Self::X085 => 85,
            Self::X100 => 100,
            Self::X115 => 115,
            Self::X125 => 125,
            Self::X150 => 150,
        }
    }

    pub fn from_ini(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "0" | "0.85x" | "0.85" => Some(Self::X085),
            "1" | "1.0x" | "1x" | "1.0" => Some(Self::X100),
            "2" | "1.15x" | "1.15" => Some(Self::X115),
            "3" | "1.25x" | "1.25" => Some(Self::X125),
            "4" | "1.5x" | "1.50x" | "1.5" => Some(Self::X150),
            _ => None,
        }
    }
}

/// Startup choice shared by the launcher and renderer through `[Launcher] Bindless`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BindlessMode {
    Disabled,
    #[default]
    Auto,
    Enabled,
}

impl BindlessMode {
    pub const ALL: [Self; 3] = [Self::Disabled, Self::Auto, Self::Enabled];
    pub const LABELS: [&'static str; 3] = ["Disabled", "Auto", "Enabled"];

    pub const fn from_choice(index: usize) -> Self {
        match index {
            0 => Self::Disabled,
            2 => Self::Enabled,
            _ => Self::Auto,
        }
    }

    pub const fn to_choice(self) -> usize {
        match self {
            Self::Disabled => 0,
            Self::Auto => 1,
            Self::Enabled => 2,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Enabled => "Enabled",
            Self::Disabled => "Disabled",
        }
    }

    pub fn from_ini(value: &str) -> Self {
        match value.trim() {
            s if s.eq_ignore_ascii_case("Enabled") => Self::Enabled,
            s if s.eq_ignore_ascii_case("Disabled") => Self::Disabled,
            _ => Self::Auto,
        }
    }
}

/// Minimum user-selectable FPS limit.
pub const MIN_FPS_LIMIT: u32 = 30;
/// Maximum user-selectable FPS limit.
pub const MAX_FPS_LIMIT: u32 = 120;

/// Reads `[Launcher] BorderlessFullScreen` (`paragon.ini`). Full screen is borderless unless the value says off.
pub fn borderless_from_ini(raw: Option<&str>) -> bool {
    !raw.is_some_and(|raw| matches!(raw.trim().to_ascii_lowercase().as_str(), "0" | "false" | "off" | "no"))
}

/// The value `[Launcher] BorderlessFullScreen` is saved with, or `None` (the key removed) for the default.
pub const fn borderless_ini_value(borderless: bool) -> Option<&'static str> {
    if borderless { None } else { Some("false") }
}

/// User-configurable frame rate cap persisted in `[Launcher] FpsLimit` (`paragon.ini`).
///
/// `Off` leaves the frame rate uncapped (or governed by V-Sync); `Limited(fps)` caps the main loop
/// to `fps` frames per second. Both the launcher and the in-game Video tab expose the canonical
/// [`Self::PRESETS`] stepped slider (`Off`, `30`, `40`, `45`, `60`, `72`, `75`, `90`, `120` FPS).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FpsLimit {
    #[default]
    Off,
    Limited(u32),
}

impl FpsLimit {
    /// Canonical stepped-slider presets shared by the launcher and the in-game Video tab.
    pub const PRESETS: [Self; 9] = [
        Self::Off,
        Self::Limited(30),
        Self::Limited(40),
        Self::Limited(45),
        Self::Limited(60),
        Self::Limited(72),
        Self::Limited(75),
        Self::Limited(90),
        Self::Limited(120),
    ];

    /// Maximum zero-based index on the stepped FPS limit slider (`0..=SLIDER_MAX_STEP`).
    pub const SLIDER_MAX_STEP: usize = Self::PRESETS.len() - 1;

    /// Returns the numeric cap in frames per second, or `None` when uncapped.
    pub const fn fps(self) -> Option<u32> {
        match self {
            Self::Off => None,
            Self::Limited(n) => Some(n),
        }
    }

    /// Converts a zero-based stepped-slider choice index (`0..=SLIDER_MAX_STEP`) into an [`FpsLimit`].
    pub const fn from_choice(index: usize) -> Self {
        if index >= Self::PRESETS.len() {
            Self::PRESETS[Self::PRESETS.len() - 1]
        } else {
            Self::PRESETS[index]
        }
    }

    /// Converts an [`FpsLimit`] into its stepped-slider choice index (`0` for `Off`, or the nearest
    /// numeric preset index in `1..=SLIDER_MAX_STEP`).
    pub const fn to_choice(self) -> usize {
        match self {
            Self::Off => 0,
            Self::Limited(fps) => {
                let mut best_idx = 1;
                let mut best_dist = u32::MAX;
                let mut i = 1;
                while i < Self::PRESETS.len() {
                    if let Self::Limited(preset) = Self::PRESETS[i] {
                        let dist = fps.abs_diff(preset);
                        if dist < best_dist {
                            best_dist = dist;
                            best_idx = i;
                        }
                    }
                    i += 1;
                }
                best_idx
            }
        }
    }

    /// Formats this FPS limit for display using the shared i18n catalog (`"Off"` or `"{0} FPS"`).
    pub fn format_label(self, catalog: &crate::i18n::Catalog) -> String {
        match self {
            Self::Off => catalog.tr("Off").to_owned(),
            Self::Limited(fps) => {
                let n = fps.to_string();
                catalog.trf("{0} FPS", &[n.as_str()])
            }
        }
    }

    /// Localized display labels for every entry in [`Self::PRESETS`].
    pub fn preset_labels(catalog: &crate::i18n::Catalog) -> Vec<String> {
        Self::PRESETS.iter().map(|p| p.format_label(catalog)).collect()
    }

    /// Parses `[Launcher] FpsLimit` or `PARAGON_FPS_LIMIT`.
    ///
    /// `"off"` / `"0"` / `"unlimited"` / `"none"` yield `Some(Self::Off)`. Positive integers are clamped
    /// to at least [`MIN_FPS_LIMIT`] (`30`) and at most [`MAX_FPS_LIMIT`] (`120`).
    pub fn from_ini(raw: &str) -> Option<Self> {
        let trimmed = raw.trim().to_ascii_lowercase();
        let trimmed = trimmed.strip_suffix("fps").map_or(trimmed.as_str(), str::trim);
        match trimmed {
            "" => None,
            "0" | "off" | "false" | "none" | "unlimited" => Some(Self::Off),
            other => other
                .parse::<u32>()
                .ok()
                .map(|n| Self::Limited(n.clamp(MIN_FPS_LIMIT, MAX_FPS_LIMIT))),
        }
    }

    /// Formats the canonical INI value when limited (`"60"`), or `None` when `Off` (key omitted).
    pub fn ini_value(self) -> Option<String> {
        self.fps().map(|n| n.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fps_limit_roundtrips_presets_and_ini() {
        assert_eq!(FpsLimit::default(), FpsLimit::Off);
        assert_eq!(FpsLimit::SLIDER_MAX_STEP, 8);
        assert_eq!(FpsLimit::Off.ini_value(), None);

        for (idx, preset) in FpsLimit::PRESETS.iter().copied().enumerate() {
            assert_eq!(FpsLimit::from_choice(idx), preset);
            assert_eq!(preset.to_choice(), idx);
        }
        assert_eq!(FpsLimit::from_choice(99), FpsLimit::Limited(MAX_FPS_LIMIT));
        // Arbitrary hand-edited INI values snap to the nearest preset on the stepped slider.
        assert_eq!(FpsLimit::Limited(65).to_choice(), FpsLimit::Limited(60).to_choice());
        assert_eq!(FpsLimit::Limited(70).to_choice(), FpsLimit::Limited(72).to_choice());
        assert_eq!(FpsLimit::Limited(60).ini_value().as_deref(), Some("60"));

        let catalog = crate::i18n::Catalog::load("fr-FR", &[]);
        let labels = FpsLimit::preset_labels(&catalog);
        assert_eq!(labels.len(), FpsLimit::PRESETS.len());
        assert_eq!(labels[0], catalog.tr("Off"));
        assert_eq!(labels[4], "60 IPS");

        assert_eq!(FpsLimit::from_ini("off"), Some(FpsLimit::Off));
        assert_eq!(FpsLimit::from_ini("0"), Some(FpsLimit::Off));
        assert_eq!(FpsLimit::from_ini("unlimited"), Some(FpsLimit::Off));
        assert_eq!(FpsLimit::from_ini("60"), Some(FpsLimit::Limited(60)));
        assert_eq!(FpsLimit::from_ini("75 FPS"), Some(FpsLimit::Limited(75)));
        assert_eq!(FpsLimit::from_ini("15"), Some(FpsLimit::Limited(30)));
        assert_eq!(FpsLimit::from_ini("240"), Some(FpsLimit::Limited(120)));
        assert_eq!(FpsLimit::from_ini("bogus"), None);
    }

    #[test]
    fn ui_scale_and_font_scale_presets_roundtrip() {
        for (i, preset) in UiScalePreset::ALL.iter().copied().enumerate() {
            assert_eq!(UiScalePreset::from_choice(i), preset);
            assert_eq!(preset.to_choice(), i);
            assert_eq!(UiScalePreset::from_ini(preset.label()), Some(preset));
        }
        assert_eq!(UiScalePreset::from_ini("Large (115%)"), Some(UiScalePreset::P115));
        assert_eq!(UiScalePreset::from_ini("Compact (85%)"), Some(UiScalePreset::P85));

        for (i, preset) in FontScalePreset::ALL.iter().copied().enumerate() {
            assert_eq!(FontScalePreset::from_choice(i), preset);
            assert_eq!(preset.to_choice(), i);
            assert_eq!(FontScalePreset::from_ini(preset.label()), Some(preset));
        }
    }
}
