use super::{Languages, VOICE, campaign, language, set_language, set_voice, settled_languages, skipped_side, voice};

fn dds(width: u32, height: u32) -> Vec<u8> {
    let mut b = vec![0u8; 128];
    b[12..16].copy_from_slice(&height.to_le_bytes());
    b[16..20].copy_from_slice(&width.to_le_bytes());
    b
}

#[test]
fn a_skip_drops_the_top_mip_while_the_halves_stay_blocks() {
    assert_eq!(skipped_side(&dds(1024, 512), 1), 512);
    assert_eq!(skipped_side(&dds(1024, 512), 0), 0);
    // 4 -> 2 is not a multiple of 4 (0x0084BFA0 stops): nothing dropped.
    assert_eq!(skipped_side(&dds(4, 4), 1), 0);
    assert_eq!(skipped_side(&dds(8, 8), 1), 4);
    assert_eq!(skipped_side(&dds(256, 8), 1), 128);
    assert_eq!(skipped_side(&dds(256, 4), 1), 0);
}

/// The index is built for the language the options name and for en-us where they name none
/// (install::Options::language).
#[test]
fn the_language_is_the_options_and_en_us_by_default() {
    assert_eq!((language().as_str(), campaign().as_str()), ("en-us", "Single Player"));
    set_language("de-de");
    assert_eq!(language(), "de-de");
    set_language(" ");
    assert_eq!(language(), "en-us");
}

/// The voice folders are the VOLanguage's where it is set, else the Locale's (install::Options::voice).
#[test]
fn the_voice_is_its_own_where_set() {
    set_voice("fr-fr");
    assert_eq!(voice(), "fr-fr");
    set_voice(" ");
    assert_eq!(*VOICE.lock().unwrap(), None, "an empty voice is the Locale's");
}

/// `SetUpFileAliases` (0x0040F000) over an install whose text is Czech and whose voice is English only, as the
/// game's text-only localizations shipped: the Locale cs-cz is kept (its talk table is there), the VOLanguage cs-cz
/// gives way to en-us (no such voice folder), an unset Locale takes the setup's language, and a missing folder
/// keeps what is given.
#[test]
fn the_languages_settle_on_what_the_install_has() {
    let game = std::env::temp_dir().join(format!("paragon-languages-{}", std::process::id()));
    let vo = game
        .join("packages")
        .join("core")
        .join("audio")
        .join("vo")
        .join("en-us");
    let tables = game.join("packages").join("core").join("data").join("talktables");
    std::fs::create_dir_all(&vo).unwrap();
    std::fs::create_dir_all(&tables).unwrap();
    for table in ["core_cs-cz.tlk", "core_en-us.tlk", "core_en-us_f.tlk"] {
        std::fs::write(tables.join(table), b"").unwrap();
    }
    let settled = |locale: &str, voice: &str, setup: &str| settled_languages(&game, locale, voice, setup);
    assert_eq!(
        settled("cs-cz", "cs-cz", ""),
        Languages {
            locale: "cs-cz".into(),
            voice: "en-us".into()
        }
    );
    // Unset, each takes the setup's language where the install has it, else en-us.
    assert_eq!(
        settled("", "", "cs-cz"),
        Languages {
            locale: "cs-cz".into(),
            voice: "en-us".into()
        }
    );
    // Matched in any case of the letters, and kept as given.
    assert_eq!(settled("EN-US", "En-Us", "").locale, "EN-US");
    let none = std::env::temp_dir().join(format!("paragon-languages-none-{}", std::process::id()));
    assert_eq!(
        settled_languages(&none, "de-de", "pl-pl", "cs-cz"),
        Languages {
            locale: "de-de".into(),
            voice: "pl-pl".into()
        }
    );
    std::fs::remove_dir_all(&game).unwrap();
}

/// The tests below set the one texture quality the process has; they take turns.
static QUALITY: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// `BuildTextureFolders` (0x005FB800): quality 2 reads the "high" folder (0x005FB85A's JZ to L"high", 0xADE3A8).
#[test]
fn quality_two_reads_the_high_folder() {
    let _turn = QUALITY.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    super::set_texture_quality(2);
    assert_eq!(super::texture_folder(), "high");
}

/// `BuildTextureFolders` (0x005FB800): every other quality reads "medium" (L"medium", 0xADE3B4), those outside 0 to
/// 2 as well: the exe asks only whether it is 2.
#[test]
fn every_other_quality_reads_the_medium_folder() {
    let _turn = QUALITY.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    for quality in [0, 1, 3, -1] {
        super::set_texture_quality(quality);
        assert_eq!(super::texture_folder(), "medium", "quality {quality}");
    }
    super::set_texture_quality(2);
}

/// `SetTextureQuality` (0x00459060) hands `SetMipSkip` (0x00844F70) 2 at quality 0 (NEG/SBB/ADD 2 at 0x0045908C),
/// stored at +0xAC; the loaders drop that less one: one mip.
#[test]
fn quality_zero_drops_one_mip() {
    let _turn = QUALITY.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    super::set_texture_quality(0);
    assert_eq!(super::mip_skip(), 1);
    super::set_texture_quality(2);
}

/// `SetTextureQuality` (0x00459060) hands `SetMipSkip` (0x00844F70) 1 at qualities 1 and 2: no mip dropped.
#[test]
fn qualities_one_and_two_drop_no_mip() {
    let _turn = QUALITY.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    for quality in [1, 2] {
        super::set_texture_quality(quality);
        assert_eq!(super::mip_skip(), 0, "quality {quality}");
    }
    super::set_texture_quality(2);
}

/// `SetMipSkip` (0x00844F70) stores over the old value (0x00844F7C): the last quality set rules the skip.
#[test]
fn the_last_quality_set_rules_the_mip_skip() {
    let _turn = QUALITY.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    super::set_texture_quality(0);
    super::set_texture_quality(2);
    assert_eq!(super::mip_skip(), 0, "0 then 2");
    super::set_texture_quality(2);
    super::set_texture_quality(0);
    assert_eq!(super::mip_skip(), 1, "2 then 0");
    super::set_texture_quality(2);
}

/// `SetMipSkip` (0x00844F70) leaves +0xAC as it is when handed the value it holds (the JZ at 0x00844F7A).
#[test]
fn setting_the_held_quality_again_keeps_the_mip_skip() {
    let _turn = QUALITY.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    for (quality, skip) in [(0, 1), (2, 0)] {
        super::set_texture_quality(quality);
        super::set_texture_quality(quality);
        assert_eq!(super::mip_skip(), skip, "quality {quality} twice");
    }
    super::set_texture_quality(2);
}

/// `SetTextureQuality` (0x00459060) asks only whether the quality is 0 (NEG/SBB at 0x0045908C): a quality outside 0
/// to 2 hands `SetMipSkip` 1, so no mip is dropped.
#[test]
fn a_quality_outside_the_range_drops_no_mip() {
    let _turn = QUALITY.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    for quality in [-1, 3] {
        super::set_texture_quality(quality);
        assert_eq!(super::mip_skip(), 0, "quality {quality}");
    }
    super::set_texture_quality(2);
}
