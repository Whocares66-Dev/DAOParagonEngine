use super::{Languages, campaign, language, set_language, set_voice, settled_languages, skipped_side, voice};

fn dds_header(width: u32, height: u32, mips: Option<u32>, fourcc: Option<&[u8; 4]>) -> Vec<u8> {
    let mut b = vec![0u8; 128];
    b[..4].copy_from_slice(b"DDS ");
    if let Some(count) = mips {
        b[8..12].copy_from_slice(&0x2_0000u32.to_le_bytes());
        b[28..32].copy_from_slice(&count.to_le_bytes());
    }
    b[12..16].copy_from_slice(&height.to_le_bytes());
    b[16..20].copy_from_slice(&width.to_le_bytes());
    if let Some(code) = fourcc {
        b[80..84].copy_from_slice(&0x4u32.to_le_bytes());
        b[84..88].copy_from_slice(code);
    }
    b
}

#[test]
fn a_skip_drops_the_top_mip_while_the_halves_stay_blocks() {
    let bc = |w, h| dds_header(w, h, Some(4), Some(b"DXT1"));
    assert_eq!(skipped_side(&bc(1024, 512), 1), 512);
    assert_eq!(skipped_side(&bc(1024, 512), 0), 0);
    // 4 -> 2 is not a multiple of 4 (0x0084B800 stops): nothing dropped.
    assert_eq!(skipped_side(&bc(4, 4), 1), 0);
    assert_eq!(skipped_side(&bc(8, 8), 1), 4);
    assert_eq!(skipped_side(&bc(256, 8), 1), 128);
    assert_eq!(skipped_side(&bc(256, 4), 1), 0);
    // Every BC format in IsCompressedFormatId (0x0084AEF0) applies the multiple-of-4 guard.
    for code in [b"DXT1", b"DXT3", b"DXT5", b"ATI2"] {
        assert_eq!(skipped_side(&dds_header(4, 4, Some(3), Some(code)), 1), 0);
    }
}

/// `CreateTexture2DFromDDS` (0x0084B280): uncompressed 2D DDS textures halve with `(dim + 1) >> 1` without a
/// block-multiple guard, and both loaders require `mips > skip && skip > 0` (reading `dwMipMapCount` only when
/// `DDSD_MIPMAPCOUNT` is set).
#[test]
fn uncompressed_mip_skip_uses_ceil_halving_and_checks_mip_count() {
    let raw = |w, h, mips| dds_header(w, h, mips, None);
    assert_eq!(skipped_side(&raw(4, 4, Some(3)), 1), 2);
    assert_eq!(skipped_side(&raw(256, 4, Some(3)), 1), 128);
    // Odd dimensions round up via `(dim + 1) >> 1`: 5 -> 3, 7 -> 4, 9 -> 5 -> 3.
    assert_eq!(skipped_side(&raw(5, 5, Some(3)), 1), 3);
    assert_eq!(skipped_side(&raw(7, 3, Some(3)), 1), 4);
    assert_eq!(skipped_side(&raw(9, 5, Some(4)), 2), 3);
    // Non-BC FourCC (e.g. D3DFMT_A16B16G16R16F = 113) takes the uncompressed path.
    let fp16_fourcc = 113u32.to_le_bytes();
    assert_eq!(skipped_side(&dds_header(4, 4, Some(3), Some(&fp16_fourcc)), 1), 2);
    // Missing DDSD_MIPMAPCOUNT or `mips <= skip` skips nothing in either path.
    assert_eq!(skipped_side(&raw(1024, 512, None), 1), 0);
    assert_eq!(skipped_side(&raw(1024, 512, Some(1)), 1), 0);
    assert_eq!(skipped_side(&dds_header(1024, 512, None, Some(b"DXT5")), 1), 0);
    assert_eq!(skipped_side(&dds_header(1024, 512, Some(1), Some(b"DXT5")), 1), 0);
    assert_eq!(skipped_side(&dds_header(1024, 512, Some(2), Some(b"DXT5")), 2), 0);
}

/// Index::build uses Locale for the talk tables and, unless VOLanguage overrides it, for the voice folder.
#[test]
fn voice_follows_the_locale_unless_overridden() {
    assert_eq!(campaign(), "Single Player");
    assert_eq!((language().as_str(), voice().as_str()), ("en-us", "en-us"));
    set_language(" de-de ");
    assert_eq!(language(), "de-de");
    assert_eq!(voice(), "de-de");
    set_voice(" fr-fr ");
    assert_eq!(voice(), "fr-fr");
    set_voice(" ");
    assert_eq!(voice(), "de-de");
    set_language(" ");
    assert_eq!((language().as_str(), voice().as_str()), ("en-us", "en-us"));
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

/// BuildTextureFolders (0x005FB800) selects high only at 2. SetTextureQuality (0x00459060) sets the
/// skip to 2 only at 0, otherwise 1. The compressed loader (0x0084B800) drops that many mips less one.
/// Repeat and change settings in both directions to exercise SetMipSkip (0x00844F70).
#[test]
fn texture_quality_selects_the_folder_and_mip_skip() {
    for (quality, folder, skip) in [
        (0, "medium", 1),
        (0, "medium", 1),
        (2, "high", 0),
        (2, "high", 0),
        (0, "medium", 1),
        (1, "medium", 0),
        (-1, "medium", 0),
        (3, "medium", 0),
    ] {
        super::set_texture_quality(quality);
        assert_eq!(
            (super::texture_folder(), super::mip_skip()),
            (folder, skip),
            "quality {quality}"
        );
    }
    super::set_texture_quality(2);
}
