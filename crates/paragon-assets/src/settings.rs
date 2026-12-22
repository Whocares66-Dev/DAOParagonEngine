use std::path::Path;

use crate::install;

/// Startup choice shared by the launcher and renderer through `[Launcher] Bindless`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BindlessMode {
    #[default]
    Auto,
    Enabled,
    Disabled,
}

impl BindlessMode {
    pub fn label(self) -> &'static str {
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

/// The texture quality set ([`set_texture_quality`]).
pub fn texture_quality() -> i32 {
    TEXTURE_QUALITY.load(std::sync::atomic::Ordering::Relaxed)
}

/// The texture quality option (`VideoOptions.TexturePack`, 0 to 2; the game's `g_textureQuality`, set by
/// `SetTextureQuality` 0x00459060 from `EclipseGame::InitializeGraphics`). 2, the file's default, until set.
static TEXTURE_QUALITY: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(2);

/// Sets the texture quality. Set it before the index is built (it chooses the folder) and before textures are decoded
/// (it chooses the mips skipped).
pub fn set_texture_quality(quality: i32) {
    TEXTURE_QUALITY.store(quality, std::sync::atomic::Ordering::Relaxed);
}

static LANGUAGE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
static VOICE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
static CAMPAIGN: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Sets the language ("de-de"); an empty one is "en-us".
pub fn set_language(language: &str) {
    *LANGUAGE.lock().unwrap() = Some(language.trim().to_owned()).filter(|l| !l.is_empty());
}

/// The language the index is built for: "en-us" until set.
pub fn language() -> String {
    LANGUAGE.lock().unwrap().clone().unwrap_or_else(|| "en-us".into())
}

/// Sets the voice's language ("en-us"); an empty one is the [`language`]'s.
pub fn set_voice(voice: &str) {
    *VOICE.lock().unwrap() = Some(voice.trim().to_owned()).filter(|l| !l.is_empty());
}

/// The language whose voice folders (`audio\vo\<voice>`) the game plays: the one set, else the [`language`]'s.
pub fn voice() -> String {
    VOICE.lock().unwrap().clone().unwrap_or_else(language)
}

/// The two languages the game plays in, as `EclipseGame::SetUpFileAliases` (0x0040F000) settles them at start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Languages {
    /// The text's (the options' Locale, +0x118): the talk tables and the locale folders.
    pub locale: String,
    /// The voice's (the options' VOLanguage, +0x140): the voice folders.
    pub voice: String,
}

/// The languages `EclipseGame::SetUpFileAliases` (0x0040F000) settles on.
pub fn settled_languages(game: &Path, locale: &str, voice: &str, setup: &str) -> Languages {
    let (locale, voice) = install::settled_languages(game, locale, voice, setup);
    Languages { locale, voice }
}

/// Fill the caller's UTF-16 buffer with the installer's language code and report bytes read.
/// Core supplies the fixed buffer for ReadInstalledCode (0x00402270).
pub fn setup_language(buffer: &mut [u16]) -> Option<usize> {
    #[cfg(windows)]
    {
        crate::registry::read_string(crate::registry::BIOWARE_KEY, "Language", Some(buffer))
    }
    #[cfg(not(windows))]
    {
        let _ = buffer;
        None
    }
}

/// Sets the campaign ("Single Player", "Awakening" as AddIns.xml's ExtendedModuleUID names it; empty for none).
pub fn set_campaign(campaign: &str) {
    *CAMPAIGN.lock().unwrap() = Some(campaign.to_owned());
}

/// The campaign the index is built for: "Single Player" until set.
pub fn campaign() -> String {
    CAMPAIGN
        .lock()
        .unwrap()
        .clone()
        .unwrap_or_else(|| "Single Player".into())
}

/// The folder of `packages\core\textures` the quality reads: "high" at 2, "medium" otherwise.
pub fn texture_folder() -> &'static str {
    if TEXTURE_QUALITY.load(std::sync::atomic::Ordering::Relaxed) == 2 {
        "high"
    } else {
        "medium"
    }
}

/// The mips the quality drops from the top of every texture: one at quality 0, none otherwise.
pub fn mip_skip() -> u32 {
    u32::from(TEXTURE_QUALITY.load(std::sync::atomic::Ordering::Relaxed) == 0)
}

/// The side the loader's mip skip leaves of a DDS file's largest picture, as `Picture::decode`'s `side_most` (0: the
/// largest, nothing skipped). Both `CreateTexture2DFromDDS` (0x0084B280) and `CreateCompressedTexture2DFromDDS`
/// (0x0084B800) require `mips > skip && skip > 0`, where `mips` is `dwMipMapCount` when `DDSD_MIPMAPCOUNT` (0x20000)
/// is set and 1 otherwise. Block-compressed formats (`IsCompressedFormatId` 0x0084AEF0: DXT1, DXT3, DXT5, ATI2) halve
/// with `>> 1` (clamping 0 to 1) and stop when a halved side is not a multiple of 4; uncompressed formats halve with
/// `(dim + 1) >> 1` without the block-multiple guard.
///
/// `CreateCompressedTexture2DFromDDS` (0x0084B800) first takes from `mips` every level whose width or height is under
/// 4 (unless its caller keeps the small levels), and only then compares what is left with the skip; the count here is
/// the header's, those levels included. For the skips [`mip_skip`] gives, 0 and 1, the two agree: where the reduced
/// count is 1 the file's second level has a side under 4, so its first has one of 4 to 7 (the exe's reduction does not
/// end for a first level with a side under 4), half of that is no multiple of 4, and the halving loop below leaves the
/// picture whole as the exe's failed comparison does. A skip of 2 or more would need the reduced count.
pub(crate) fn skipped_side(dds: &[u8], skip: u32) -> u32 {
    const DDSD_MIPMAPCOUNT: u32 = 0x2_0000;
    const DDPF_FOURCC: u32 = 0x4;

    if skip == 0 {
        return 0;
    }
    let word = |at: usize| {
        dds.get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let (Some(flags), Some(height), Some(width), Some(mip_count), Some(pf_flags), Some(fourcc)) =
        (word(8), word(12), word(16), word(28), word(80), dds.get(84..88))
    else {
        return 0;
    };
    let mips = if (flags & DDSD_MIPMAPCOUNT) != 0 { mip_count } else { 1 };
    if mips <= skip {
        return 0;
    }
    let compressed = (pf_flags & DDPF_FOURCC) != 0 && matches!(fourcc, b"DXT1" | b"DXT3" | b"DXT5" | b"ATI2");
    let (mut h, mut w) = (height, width);
    if compressed {
        for _ in 0..skip {
            let (nh, nw) = (h >> 1, w >> 1);
            if (nh & 3) != 0 || (nw & 3) != 0 {
                break;
            }
            h = nh.max(1);
            w = nw.max(1);
        }
    } else {
        for _ in 0..skip {
            h = ((u64::from(h) + 1) >> 1) as u32;
            w = ((u64::from(w) + 1) >> 1) as u32;
        }
    }
    if (h, w) == (height, width) { 0 } else { h.max(w) }
}

#[cfg(test)]
mod tests;
