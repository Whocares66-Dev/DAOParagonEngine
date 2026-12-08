use std::path::Path;

use crate::install;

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

/// The language the game's setup recorded (`Language::ReadInstalledCode` 0x00402270 and `CodeToLocaleName` 0x00402390),
/// as its code ("de-de"); empty where there is none.
pub fn setup_language() -> String {
    #[cfg(windows)]
    {
        const HKEY_LOCAL_MACHINE: usize = 0x8000_0002;
        const RRF_RT_REG_SZ: u32 = 0x0000_0002;
        const RRF_SUBKEY_WOW6432KEY: u32 = 0x0001_0000;
        #[link(name = "advapi32")]
        unsafe extern "system" {
            fn RegGetValueW(
                hkey: usize,
                sub_key: *const u16,
                value: *const u16,
                flags: u32,
                data_type: *mut u32,
                data: *mut std::ffi::c_void,
                data_bytes: *mut u32,
            ) -> i32;
        }
        let sub_key: Vec<u16> = "SOFTWARE\\BioWare\\Dragon Age\0".encode_utf16().collect();
        let value_name: Vec<u16> = "Language\0".encode_utf16().collect();
        let mut buf = [0u16; 129];
        let mut bytes = ((buf.len() - 1) * 2) as u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                sub_key.as_ptr(),
                value_name.as_ptr(),
                RRF_RT_REG_SZ | RRF_SUBKEY_WOW6432KEY,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        if status != 0 || bytes == 0 {
            return String::new();
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let raw = String::from_utf16_lossy(&buf[..len]);
        install::setup_language_code(&raw).to_owned()
    }
    #[cfg(not(windows))]
    {
        String::new()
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
/// largest, nothing skipped). The block-compressed loader stops dropping while a halved side is not a multiple of 4
/// (0x0084BFA0's loop; an uncompressed file is taken alike, INFERRED: that loader, 0x0084B0xx's variants, is unread).
pub(crate) fn skipped_side(dds: &[u8], skip: u32) -> u32 {
    let word = |at: usize| {
        dds.get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let (Some(height), Some(width)) = (word(12), word(16)) else {
        return 0;
    };
    let mut side = height.max(width);
    let (mut h, mut w) = (height, width);
    for _ in 0..skip {
        let (nh, nw) = (h / 2, w / 2);
        if nh == 0 || nw == 0 || nh % 4 != 0 || nw % 4 != 0 {
            break;
        }
        (h, w, side) = (nh, nw, nh.max(nw));
    }
    if (h, w) == (height, width) { 0 } else { side }
}

#[cfg(test)]
mod tests;
