use super::cache::CACHE_FILE;
use super::*;
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

fn temp_dir(tag: &str) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("paragon_install_test_{}_{}_{}", std::process::id(), tag, id));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Builds a minimal ERF V2.0 or V2.2 archive in memory.
fn make_erf(version: erf::Version, flags: u32, files: &[(&str, &[u8])]) -> Vec<u8> {
    let (header_size, entry_size) = match version {
        erf::Version::V20 => (erf::HEADER_SIZE_V20, erf::ENTRY_SIZE_V20),
        erf::Version::V22 => (erf::HEADER_SIZE_V22, erf::ENTRY_SIZE_V22),
    };
    let magic = match version {
        erf::Version::V20 => b"ERF V2.0",
        erf::Version::V22 => b"ERF V2.2",
    };
    let mut out = vec![0u8; header_size + entry_size * files.len()];
    for (i, &b) in magic.iter().enumerate() {
        out[i * 2] = b;
    }
    out[16..20].copy_from_slice(&(files.len() as u32).to_le_bytes());
    if version == erf::Version::V22 {
        out[32..36].copy_from_slice(&flags.to_le_bytes());
    }
    for (i, (name, bytes)) in files.iter().enumerate() {
        let at = header_size + i * entry_size;
        for (u, ch) in name.encode_utf16().enumerate() {
            out[at + u * 2..at + u * 2 + 2].copy_from_slice(&ch.to_le_bytes());
        }
        let numbers = at + 64;
        let offset = out.len() as u32;
        let size = bytes.len() as u32;
        out[numbers..numbers + 4].copy_from_slice(&offset.to_le_bytes());
        if version == erf::Version::V22 {
            out[numbers + 4..numbers + 8].copy_from_slice(&size.to_le_bytes());
            out[numbers + 8..numbers + 12].copy_from_slice(&size.to_le_bytes());
        } else {
            out[numbers + 4..numbers + 8].copy_from_slice(&size.to_le_bytes());
        }
        out.extend_from_slice(bytes);
    }
    out
}

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

#[test]
fn priority_order_override_plugin_campaign_core_and_shipped() {
    let root = temp_dir("prio");
    let game = root.join("game");
    let docs = root.join("docs");
    let cache = root.join("cache");

    // Core ERF (priority 100005)
    let core_erf = make_erf(
        erf::Version::V20,
        0,
        &[
            ("shared.gda", b"from_core_erf"),
            ("shader.fx", b"from_core"),
            ("only_core.txt", b"core_only"),
        ],
    );
    write(&game.join("packages/core/data/2da.erf"), &core_erf);

    // Core RIM (priority 100004 — beats ERF)
    let core_rim = make_erf(erf::Version::V20, 0, &[("shared.gda", b"from_core_rim")]);
    write(&game.join("packages/core/data/global.rim"), &core_rim);

    // Campaign data (priority 50004 — beats core)
    write(&game.join("modules/single player/data/camp.gda"), b"from_campaign");

    // Plugin override (priority 2 — beats campaign, skipped by read_shipped)
    write(&game.join("bin_ship/daolib/plugins/myplug/myplug.dll"), b"dll");
    write(
        &game.join("bin_ship/daolib/plugins/myplug/override/shader.fx"),
        b"from_plugin",
    );

    // Game override (priority 1 — beats plugin)
    write(&game.join("packages/core/override/game_ovr.gda"), b"from_game_ovr");

    // Documents override (priority 0 — beats game override)
    write(&docs.join("packages/core/override/shared.gda"), b"from_docs_ovr");
    write(&docs.join("packages/core/override/game_ovr.gda"), b"from_docs_ovr2");

    let index = InstallIndex::build(&game, Some(&docs), Some(&cache), None).unwrap();
    assert_eq!(index.read("SHARED.GDA").unwrap(), b"from_docs_ovr");
    assert_eq!(index.read("game_ovr.gda").unwrap(), b"from_docs_ovr2");
    assert_eq!(index.read("camp.gda").unwrap(), b"from_campaign");
    assert_eq!(index.read("only_core.txt").unwrap(), b"core_only");

    // Plugin override is taken by read(), skipped by read_shipped()
    assert_eq!(index.read("shader.fx").unwrap(), b"from_plugin");
    assert_eq!(index.read_shipped("shader.fx").unwrap(), b"from_core");

    // Loose file lookup
    assert_eq!(
        index.file("shared.gda"),
        Some(docs.join("packages/core/override/shared.gda"))
    );
    assert_eq!(index.file("only_core.txt"), None);

    // Cache was written and can be reused on a second build
    assert!(cache.join(CACHE_FILE).is_file());
    let cached = InstallIndex::build(&game, Some(&docs), Some(&cache), None).unwrap();
    assert_eq!(cached.read("only_core.txt").unwrap(), b"core_only");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn mixed_case_lookups_preserve_resource_and_copy_order() {
    let root = temp_dir("lookup");
    let game = root.join("game");
    let data = game.join("packages/core/data");
    let long = format!("X{}.gda", "Y".repeat(27));
    let loose = game.join("packages/core/override").join(&long);

    write(&loose, b"loose");
    write(
        &data.join("a.erf"),
        &make_erf(erf::Version::V20, 0, &[("pick.gda", b"lower archive"), ("a.gda", b"a")]),
    );
    write(
        &data.join("Z.ERF"),
        &make_erf(
            erf::Version::V20,
            0,
            &[
                ("Pick.gda", b"first entry"),
                ("PICK.GDA", b"second entry"),
                ("z.gda", b"z"),
            ],
        ),
    );

    let cache = root.join("cache");
    let lower = long.to_ascii_lowercase();
    for _ in 0..2 {
        let index = InstallIndex::build(&game, None, Some(&cache), None).unwrap();
        assert_eq!(
            index.names().collect::<Vec<_>>(),
            ["a.gda", "pick.gda", &lower, "z.gda"]
        );
        // `ComesBefore` (0x004E6660) compares the archives' names with case: "Z.ERF" < "a.erf", so a.erf wins.
        assert_eq!(index.read("pIcK.GDa").unwrap(), b"lower archive");
        assert_eq!(index.read(&long).unwrap(), b"loose");
        assert_eq!(index.file(&long), Some(loose.clone()));
        assert!(index.has(&long.to_uppercase()));
        let index = crate::Index::from_install(index);
        assert_eq!(
            index.listed_files(".GdA").unwrap(),
            [&lower, "a.gda", "pick.gda", "z.gda"]
        );
        assert_eq!(index.prefix_files("xY").unwrap(), [lower.as_str()]);
        assert!(index.prefix_files("λ").unwrap().is_empty());
    }

    let _ = fs::remove_dir_all(root);
}

/// FindFiles (0x004C97C0) and DirectorySource::Scan (0x004CF690) pass the original archive name.
/// AddSource (0x004C7EA0) passes it unchanged to ResourceSource (0x004E6C50).
/// IndexSourceByType (0x004C7C50) inserts a later name first, using ECString::operator< (0x00414600).
/// The lookup key itself is case-insensitive (0x004C5C80).
#[test]
fn archive_priority_uses_case_sensitive_source_names() {
    let game = temp_dir("archive_case");
    let data = game.join("packages/core/data");
    for (archive, payload) in [("a.erf", b"one"), ("Z.ERF", b"two")] {
        write(
            &data.join(archive),
            &make_erf(erf::Version::V20, 0, &[("pick.gda", payload)]),
        );
    }
    let index = InstallIndex::build(&game, None, None, None).unwrap();
    let picked = index.read("PICK.GDA").unwrap();
    drop(index);
    fs::remove_dir_all(game).unwrap();
    assert_eq!(picked, b"one");
}

/// DirectorySource::Add (0x004D01E0) checks loose names with strictSingleDot false.
/// ErfSource::ReadDirectory (0x004D1040) accepts the literal entry names.
#[test]
fn only_valid_loose_names_can_shadow_an_archive() {
    let game = temp_dir("loose_names");
    let loose = game.join("packages/core/override");
    let long = format!("λ{}.gda", "X".repeat(160));
    let too_long = format!("{}.gda", "x".repeat(29));
    let invalid = [
        long.as_str(),
        &too_long,
        "noextension",
        ".gda",
        "notes.json",
        "café.gda",
        "a+b.gda",
    ];
    for name in invalid {
        write(&loose.join(name), b"loose");
    }
    write(
        &game.join("packages/core/data/base.erf"),
        &make_erf(erf::Version::V20, 0, &[("a+b.gda", b"archive")]),
    );
    let index = InstallIndex::build(&game, None, None, None).unwrap();
    let found: Vec<_> = invalid.into_iter().filter(|name| index.file(name).is_some()).collect();
    let picked = index.read("a+b.gda").unwrap();
    drop(index);
    fs::remove_dir_all(game).unwrap();
    assert!(found.is_empty(), "invalid loose names: {found:?}");
    assert_eq!(picked, b"archive");
}

/// ListNames (0x004E6A90) lists zero-length entries. FindResource (0x004C5C80) keeps
/// searching when ResourceSource::Find returns null for one.
#[test]
fn empty_archive_entries_are_listed_but_skipped_on_read() {
    let game = temp_dir("empty_erf");
    let data = game.join("packages/core/data");
    write(
        &data.join("a.erf"),
        &make_erf(erf::Version::V20, 0, &[("pick.gda", b"base")]),
    );
    write(
        &data.join("z.erf"),
        &make_erf(erf::Version::V20, 0, &[("pick.gda", b""), ("empty.gda", b"")]),
    );
    let index = crate::Index::build(&game, None, None).unwrap();
    let listed = index.listed_files(".gda").unwrap();
    let picked = index.read("pick.gda").unwrap();
    let missing = index.read("empty.gda");
    drop(index);
    fs::remove_dir_all(game).unwrap();
    assert_eq!(listed, ["empty.gda", "pick.gda"]);
    assert_eq!(picked, b"base");
    assert!(!missing.unwrap_err().is_read_error());
}

#[test]
fn encrypted_erf_and_plain_copies_and_addins() {
    let root = temp_dir("addins");
    let game = root.join("game");
    let docs = root.join("docs");
    let copies = root.join("copies");

    let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<AddInsList>
  <AddInItem UID="DAO_PRC_CP_1" Name="PRC_CP1_Cailan" ExtendedModuleUID="Single Player" Priority="200" Enabled="1" State="2" Format="1" BioWare="1">
<Title DefaultText="The King's Armor">
  <en-us><![CDATA[The King's Armor]]></en-us>
  <fr-fr><![CDATA[L'armure du roi]]></fr-fr>
</Title>
<Type>1</Type>
  </AddInItem>
</AddInsList>"#;
    write(&docs.join("Settings/AddIns.xml"), xml.as_bytes());

    // Encrypted ERF V2.2 (encryption = 2 -> flags = 2 << 4)
    let enc_erf = make_erf(erf::Version::V22, 2 << 4, &[("kcc100.ncs", b"cipher")]);
    write(&game.join("Addins/dao_prc_cp_1/module/data/kcc.erf"), &enc_erf);

    // Without plain copies: unreadable, whole() is false
    let idx1 = InstallIndex::build(&game, Some(&docs), None, None).unwrap();
    assert!(!idx1.whole("DAO_PRC_CP_1"));
    assert!(!idx1.has("kcc100.ncs"));
    assert_eq!(idx1.addins().len(), 1);
    assert_eq!(idx1.addins()[0].uid, "DAO_PRC_CP_1");
    assert_eq!(super::title_in(&idx1.addins()[0], "fr-FR"), "L'armure du roi");
    assert_eq!(super::title_in(&idx1.addins()[0], "ja-jp"), "The King's Armor");
    assert_eq!(super::title_in(&idx1.addins()[0], "de-de"), "");

    // With plain copies: readable, whole() is true
    write(
        &copies.join("dao_prc_cp_1/module/data/kcc.erf/kcc100.ncs"),
        b"plain_ncs",
    );
    let idx2 = InstallIndex::build(&game, Some(&docs), None, Some(&copies)).unwrap();
    assert!(idx2.whole("dao_prc_cp_1"));
    assert!(idx2.has("kcc100.ncs"));
    assert_eq!(idx2.read("kcc100.ncs").unwrap(), b"plain_ncs");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn concurrent_reads_from_same_archive() {
    let root = temp_dir("concurrent");
    let game = root.join("game");

    let erf_bytes = make_erf(
        erf::Version::V20,
        0,
        &[
            ("a.bin", b"alpha_payload_001"),
            ("b.bin", b"beta_payload_002"),
            ("c.bin", b"gamma_payload_003"),
        ],
    );
    write(&game.join("packages/core/data/multi.erf"), &erf_bytes);

    let index = Arc::new(InstallIndex::build(&game, None, None, None).unwrap());
    std::thread::scope(|s| {
        for t in 0..8 {
            let idx = Arc::clone(&index);
            s.spawn(move || {
                for _ in 0..20 {
                    let (name, expected): (&str, &[u8]) = match t % 3 {
                        0 => ("a.bin", b"alpha_payload_001"),
                        1 => ("b.bin", b"beta_payload_002"),
                        _ => ("c.bin", b"gamma_payload_003"),
                    };
                    assert_eq!(idx.read(name).unwrap(), expected);
                }
            });
        }
    });

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn read_error_vs_not_found() {
    let root = temp_dir("errors");
    let game = root.join("game");

    let loose = game.join("packages/core/override/shrink.dat");
    write(&loose, b"1234567890");
    let index = crate::Index::build(&game, None, None).unwrap();

    // Missing resource -> NotFound
    let missing = index.read("does_not_exist.gda").unwrap_err();
    assert!(!missing.is_read_error());

    // Replacing an indexed loose file with a directory -> ReadError (IsADirectory / PermissionDenied)
    fs::remove_file(&loose).unwrap();
    fs::create_dir(&loose).unwrap();
    let err = index.read("shrink.dat").unwrap_err();
    assert!(err.is_read_error());
    assert!(err.0.contains("shrink.dat"), "{err}");

    // Deleted file -> NotFound (vanished since index)
    fs::remove_dir(&loose).unwrap();
    let gone = index.read("shrink.dat").unwrap_err();
    assert!(!gone.is_read_error());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn an_indexed_archive_reports_short_reads_and_can_reopen_after_failure() {
    let root = temp_dir("archive-errors");
    let game = root.join("game");
    let archive = game.join("packages/core/data/equipment.erf");
    let bytes = make_erf(erf::Version::V20, 0, &[("equipped.uti", b"payload")]);
    write(&archive, &bytes);
    let index = crate::Index::build(&game, None, None).unwrap();

    write(&archive, b"incomplete directory");
    let error = index.read("equipped.uti").unwrap_err();
    assert!(error.is_read_error(), "{error}");

    write(&archive, &bytes);
    assert_eq!(index.read("equipped.uti").unwrap(), b"payload");
    write(&archive, &bytes[..bytes.len() - 1]);
    let error = index.read("equipped.uti").unwrap_err();
    assert!(error.is_read_error(), "{error}");

    drop(index);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn settled_languages_matches_game_rules() {
    let root = temp_dir("langs");
    let game = root.join("game");
    fs::create_dir_all(game.join("packages/core/audio/vo/en-us")).unwrap();
    fs::create_dir_all(game.join("packages/core/audio/vo/de-de")).unwrap();
    write(&game.join("packages/core/data/talktables/core_en-us.tlk"), b"x");
    write(&game.join("packages/core/data/talktables/core_fr-fr.tlk"), b"x");

    assert_eq!(
        settled_languages(&game, "fr-fr", "de-de", ""),
        ("fr-fr".to_owned(), "de-de".to_owned())
    );
    assert_eq!(
        settled_languages(&game, "pl-pl", "pl-pl", "de-de"),
        ("en-us".to_owned(), "de-de".to_owned())
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn strings_load_uses_exe_locale_fallback_and_reorders_on_every_set_gender() {
    let root = temp_dir("talk_tables");
    let game = root.join("game");
    let core_tlk = game.join("packages/core/data/talktables");
    let sp_tlk = game.join("modules/single player/data/talktables");

    // French locale:
    // - `core` has `core_fr-fr.tlk` but NO `core_fr-fr_f.tlk`; `core_en-us_f.tlk` MUST NOT be loaded.
    // - `singleplayer` has NO `singleplayer_fr-fr.tlk` (only a stray `_f`), so it MUST fall back to `en-us`
    //   for BOTH plain and `_f` (`singleplayer_en-us.tlk` and `singleplayer_en-us_f.tlk`), ignoring `singleplayer_fr-fr_f.tlk`.
    write(
        &core_tlk.join("core_fr-fr.tlk"),
        &paragon_formats::tlk::encode(&[(1, Some("core_fr")), (2, Some("only_core"))]),
    );
    write(
        &core_tlk.join("core_en-us.tlk"),
        &paragon_formats::tlk::encode(&[(1, Some("core_en"))]),
    );
    write(
        &core_tlk.join("core_en-us_f.tlk"),
        &paragon_formats::tlk::encode(&[(1, Some("core_en_f"))]),
    );

    write(
        &sp_tlk.join("singleplayer_fr-fr_f.tlk"),
        &paragon_formats::tlk::encode(&[(1, Some("sp_fr_f"))]),
    );
    write(
        &sp_tlk.join("singleplayer_en-us.tlk"),
        &paragon_formats::tlk::encode(&[(1, Some("sp_en"))]),
    );
    write(
        &sp_tlk.join("singleplayer_en-us_f.tlk"),
        &paragon_formats::tlk::encode(&[(1, Some("sp_en_f"))]),
    );

    let install = InstallIndex::build_with_options(
        &game,
        None,
        Options {
            language: "fr-fr".to_owned(),
            ..Options::default()
        },
    )
    .unwrap();
    let index = crate::Index::from_install(install);

    let mut strings = crate::Strings::load(&index).unwrap();
    assert_eq!(
        strings.tables(),
        vec![
            ("core_fr-fr.tlk".to_owned(), false),
            ("singleplayer_en-us.tlk".to_owned(), false),
            ("singleplayer_en-us_f.tlk".to_owned(), true),
        ]
    );
    // Load order: core_fr-fr.tlk is ahead of singleplayer_en-us.tlk.
    assert_eq!(strings.lookup(1).as_deref(), Some("core_fr"));

    // First SetGender(false) reverses plain tables: singleplayer_en-us.tlk moves ahead of core_fr-fr.tlk.
    strings.set_gender(false);
    assert_eq!(
        strings.tables(),
        vec![
            ("singleplayer_en-us.tlk".to_owned(), false),
            ("core_fr-fr.tlk".to_owned(), false),
            ("singleplayer_en-us_f.tlk".to_owned(), true),
        ]
    );
    assert_eq!(strings.lookup(1).as_deref(), Some("sp_en"));

    // Repeated SetGender(false) reverses plain tables again: core_fr-fr.tlk wins again!
    strings.set_gender(false);
    assert_eq!(
        strings.tables(),
        vec![
            ("core_fr-fr.tlk".to_owned(), false),
            ("singleplayer_en-us.tlk".to_owned(), false),
            ("singleplayer_en-us_f.tlk".to_owned(), true),
        ]
    );
    assert_eq!(strings.lookup(1).as_deref(), Some("core_fr"));

    // SetGender(true) moves female tables ahead while keeping plain tables in their current order.
    strings.set_gender(true);
    assert_eq!(
        strings.tables(),
        vec![
            ("singleplayer_en-us_f.tlk".to_owned(), true),
            ("core_fr-fr.tlk".to_owned(), false),
            ("singleplayer_en-us.tlk".to_owned(), false),
        ]
    );
    assert_eq!(strings.lookup(1).as_deref(), Some("sp_en_f"));
    assert_eq!(strings.lookup(2).as_deref(), Some("only_core"));

    let _ = fs::remove_dir_all(&root);
}

fn synthetic_gog_exe(slots: &[(usize, &[u8; 8])]) -> Vec<u8> {
    const IMAGE_BASE: u32 = 0x0040_0000;
    const RDATA_RVA: u32 = 0x006E_B000;
    const RDATA_RAW_PTR: u32 = 0x200;
    const RDATA_SIZE: u32 = 0x1000;
    const BASE_VA: u32 = 0x00AE_B320;
    const STRIDE: u32 = 0x0C;

    let mut pe = vec![0u8; (RDATA_RAW_PTR + RDATA_SIZE) as usize];
    pe[0..2].copy_from_slice(b"MZ");
    pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());

    let at = 0x80usize;
    pe[at..at + 4].copy_from_slice(b"PE\0\0");
    let coff = at + 4;
    pe[coff..coff + 2].copy_from_slice(&0x014Cu16.to_le_bytes());
    pe[coff + 2..coff + 4].copy_from_slice(&1u16.to_le_bytes());
    let opt_size = 0xE0u16;
    pe[coff + 16..coff + 18].copy_from_slice(&opt_size.to_le_bytes());

    let opt = coff + 20;
    pe[opt..opt + 2].copy_from_slice(&0x010Bu16.to_le_bytes());
    pe[opt + 28..opt + 32].copy_from_slice(&IMAGE_BASE.to_le_bytes());

    let sec = opt + opt_size as usize;
    pe[sec..sec + 6].copy_from_slice(b".rdata");
    pe[sec + 8..sec + 12].copy_from_slice(&RDATA_SIZE.to_le_bytes());
    pe[sec + 12..sec + 16].copy_from_slice(&RDATA_RVA.to_le_bytes());
    pe[sec + 16..sec + 20].copy_from_slice(&RDATA_SIZE.to_le_bytes());
    pe[sec + 20..sec + 24].copy_from_slice(&RDATA_RAW_PTR.to_le_bytes());

    for &(idx, digits) in slots {
        let va = BASE_VA - (idx as u32) * STRIDE;
        let file_off = (RDATA_RAW_PTR + (va - IMAGE_BASE - RDATA_RVA)) as usize;
        for (i, &d) in digits.iter().enumerate() {
            pe[file_off + i] = b'A' + (d - b'0') * 2;
        }
        pe[file_off + 8] = 0;
    }
    pe
}

fn make_encrypted_erf(module_id: u32, password_ascii: &[u8], files: &[(&str, &[u8])]) -> Vec<u8> {
    let digest = erf::md5(password_ascii);
    let key = erf::parse_wcstoui64_base0(password_ascii);
    let bf = erf::Blowfish::new(&key.to_le_bytes());

    let header_size = erf::HEADER_SIZE_V22;
    let entry_size = erf::ENTRY_SIZE_V22;
    let mut out = vec![0u8; header_size + entry_size * files.len()];
    for (i, &b) in b"ERF V2.2".iter().enumerate() {
        out[i * 2] = b;
    }
    out[16..20].copy_from_slice(&(files.len() as u32).to_le_bytes());
    out[32..36].copy_from_slice(&(2u32 << 4).to_le_bytes());
    out[36..40].copy_from_slice(&module_id.to_le_bytes());
    out[40..56].copy_from_slice(&digest);

    for (i, (name, plain)) in files.iter().enumerate() {
        let at = header_size + i * entry_size;
        for (u, ch) in name.encode_utf16().enumerate() {
            out[at + u * 2..at + u * 2 + 2].copy_from_slice(&ch.to_le_bytes());
        }
        let packed_len = plain.len().div_ceil(8) * 8;
        let mut payload = vec![0u8; packed_len];
        payload[..plain.len()].copy_from_slice(plain);
        bf.encrypt_in_place(&mut payload).unwrap();

        let numbers = at + 64;
        let offset = out.len() as u32;
        out[numbers..numbers + 4].copy_from_slice(&offset.to_le_bytes());
        out[numbers + 4..numbers + 8].copy_from_slice(&(packed_len as u32).to_le_bytes());
        out[numbers + 8..numbers + 12].copy_from_slice(&(plain.len() as u32).to_le_bytes());
        out.extend_from_slice(&payload);
    }
    out
}

#[test]
fn keyring_decrypts_v22_archive_and_cache_preserves_header_fields() {
    let root = temp_dir("keyring_cache_v4");
    let game = root.join("game");
    let cache = root.join("cache");

    // Slot 0 -> module_id 100, synthetic password "12345678".
    write(
        &game.join("bin_ship/DAOrigins.exe"),
        &synthetic_gog_exe(&[(0, b"12345678")]),
    );

    let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<AddInsList>
  <AddInItem UID="DAO_TEST_DLC" Name="TestDlc" ExtendedModuleUID="Single Player" Priority="200" Enabled="1" State="2" BioWare="1">
    <Title DefaultText="Test DLC"><en-us>Test DLC</en-us></Title>
    <Type>2</Type>
  </AddInItem>
</AddInsList>"#;
    write(&game.join("__support/userdocs/AddIns.xml"), xml.as_bytes());

    let plain = b"NCS V1.0 synthetic script!"; // 26 bytes -> 32 packed
    let enc = make_encrypted_erf(100, b"12345678", &[("test_dlc.ncs", plain)]);
    write(&game.join("Addins/dao_test_dlc/module/data/test_dlc.erf"), &enc);

    // First build: cold scan populates cache V4.
    let idx1 = InstallIndex::build(&game, None, Some(&cache), None).unwrap();
    assert!(idx1.whole("DAO_TEST_DLC"));
    assert_eq!(idx1.addins().len(), 1);
    assert_eq!(idx1.addins()[0].kind, 2);
    assert!(idx1.has("test_dlc.ncs"));
    assert_eq!(idx1.read("test_dlc.ncs").unwrap(), plain);
    assert!(cache.join(CACHE_FILE).is_file());

    // Second build: reads header (including module_id + password_digest) and entry offsets/packed from cache V4.
    let idx2 = InstallIndex::build(&game, None, Some(&cache), None).unwrap();
    assert!(idx2.whole("DAO_TEST_DLC"));
    assert!(idx2.has("test_dlc.ncs"));
    assert_eq!(idx2.read("test_dlc.ncs").unwrap(), plain);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn erf_directory_reader_rejects_oversized_directory_and_out_of_bounds_entry() {
    let root = temp_dir("malformed_erf");

    // 1. Header claims 100_000 entries in a 32-byte file -> rejected before allocating dir_buf.
    let mut huge_dir = vec![0u8; erf::HEADER_SIZE_V20];
    for (i, &b) in b"ERF V2.0".iter().enumerate() {
        huge_dir[i * 2] = b;
    }
    huge_dir[16..20].copy_from_slice(&100_000u32.to_le_bytes());
    let huge_path = root.join("huge_dir.erf");
    write(&huge_path, &huge_dir);
    let err = read_erf_directory_from_file(&fs::File::open(&huge_path).unwrap()).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::UnexpectedEof);

    // 2. Entry claims offset + size past EOF -> rejected cleanly.
    let mut bad_entry = make_erf(erf::Version::V20, 0, &[("a.txt", b"hello")]);
    // Entry 0's size is at HEADER_SIZE_V20 + 64 + 4.
    let size_at = erf::HEADER_SIZE_V20 + 68;
    bad_entry[size_at..size_at + 4].copy_from_slice(&999_999u32.to_le_bytes());
    let bad_path = root.join("bad_entry.erf");
    write(&bad_path, &bad_entry);
    let err = read_erf_directory_from_file(&fs::File::open(&bad_path).unwrap()).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn loose_file_read_picks_up_grown_and_shrunk_files_without_stale_size() {
    let root = temp_dir("loose_resize");
    let game = root.join("game");
    let path = game.join("packages/core/override/live.txt");
    write(&path, b"init");

    let index = InstallIndex::build(&game, None, None, None).unwrap();
    assert_eq!(index.read("live.txt").unwrap(), b"init");

    // Growing or shrinking the loose file after indexing reads its current bytes whole.
    fs::write(&path, b"much longer updated payload").unwrap();
    assert_eq!(index.read("live.txt").unwrap(), b"much longer updated payload");
    fs::write(&path, b"hi").unwrap();
    assert_eq!(index.read("live.txt").unwrap(), b"hi");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn cif_selection_respects_override_priority_before_ranking_packages() {
    let root = temp_dir("cif_prio");
    let game = root.join("game");
    let docs = root.join("docs");

    let make_cif = |pkgs: &[&str]| {
        let mut w = paragon_formats::gff4_writer::Writer::new("CIF ", "V0.1");
        let root_s = w.root(
            "CIF ",
            &[paragon_formats::gff4_writer::FieldSpec::typed(
                17_124,
                paragon_formats::gff4::Type::String,
                paragon_formats::gff4::LIST,
            )],
        );
        w.strings(root_s, 17_124, pkgs);
        w.save()
    };

    // Campaign CIF lists pkg_a before pkg_b; Documents override CIF reverses them to pkg_b before pkg_a.
    write(
        &game.join("modules/single player/singleplayer.cif"),
        &make_cif(&["pkg_a", "pkg_b"]),
    );
    write(
        &docs.join("packages/core/override/singleplayer.cif"),
        &make_cif(&["pkg_b", "pkg_a"]),
    );
    write(&game.join("packages/pkg_a/data/shared.txt"), b"from_a");
    write(&game.join("packages/pkg_b/data/shared.txt"), b"from_b");

    let index = InstallIndex::build(&game, Some(&docs), None, None).unwrap();
    assert_eq!(index.read("shared.txt").unwrap(), b"from_b");

    let _ = fs::remove_dir_all(&root);
}

/// Improvement over the exe (bf457d991): without the profile's AddIns.xml the install's `__support/userdocs` list is
/// read, and without that each add-in folder's `manifest.xml`, where the exe would load no add-in
/// (`CreateDefaultAddInsXml` 0x005F16C0); the profile's list still comes first.
#[test]
fn addins_fallback_uses_userdocs_then_manifest_xml() {
    let root = temp_dir("addins_fallback");
    let game = root.join("game");
    let docs = root.join("docs");

    let manifest = r#"<?xml version="1.0" encoding="utf-8"?>
<Manifest Type="AddIn">
  <AddInsList>
    <AddInItem UID="DAO_MAN_DLC" Name="ManifestDlc" ExtendedModuleUID="Single Player" Priority="150" Enabled="1" State="2">
      <Title DefaultText="From Manifest"><en-us>From Manifest</en-us></Title>
      <Type>1</Type>
    </AddInItem>
  </AddInsList>
</Manifest>"#;
    write(&game.join("Addins/dao_man_dlc/manifest.xml"), manifest.as_bytes());
    write(&game.join("Addins/dao_man_dlc/module/data/item.gda"), b"gda");

    // Neither docs/Settings/AddIns.xml nor __support/userdocs/AddIns.xml -> falls back to manifest.xml.
    let idx_man = InstallIndex::build(&game, Some(&docs), None, None).unwrap();
    assert_eq!(idx_man.addins().len(), 1);
    assert_eq!(idx_man.addins()[0].uid, "DAO_MAN_DLC");
    assert_eq!(idx_man.addins()[0].kind, 1);
    assert!(idx_man.whole("DAO_MAN_DLC"));

    // Adding __support/userdocs/AddIns.xml takes precedence over manifest scan.
    let userdocs_xml = r#"<?xml version="1.0" encoding="utf-8"?>
<AddInsList>
  <AddInItem UID="DAO_MAN_DLC" Name="UserdocsDlc" ExtendedModuleUID="Single Player" Priority="150" Enabled="1" State="2" Format="1">
    <Title DefaultText="From Userdocs"><en-us>From Userdocs</en-us></Title>
    <Type>2</Type>
  </AddInItem>
</AddInsList>"#;
    write(&game.join("__support/userdocs/AddIns.xml"), userdocs_xml.as_bytes());
    let idx_ud = InstallIndex::build(&game, Some(&docs), None, None).unwrap();
    assert_eq!(idx_ud.addins()[0].titles[0], "From Userdocs");
    assert_eq!(idx_ud.addins()[0].kind, 2);

    // Adding docs/Settings/AddIns.xml takes precedence over __support/userdocs/AddIns.xml.
    let docs_xml = r#"<?xml version="1.0" encoding="utf-8"?>
<AddInsList>
  <AddInItem UID="DAO_MAN_DLC" Name="DocsDlc" ExtendedModuleUID="Single Player" Priority="150" Enabled="1" State="2" Format="1">
    <Title DefaultText="From Docs"><en-us>From Docs</en-us></Title>
    <Type>2</Type>
  </AddInItem>
</AddInsList>"#;
    write(&docs.join("Settings/AddIns.xml"), docs_xml.as_bytes());
    let idx_docs = InstallIndex::build(&game, Some(&docs), None, None).unwrap();
    assert_eq!(idx_docs.addins()[0].titles[0], "From Docs");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn disabled_addin_tlk_does_not_mask_core_en_us_fallback() {
    let root = temp_dir("disabled_tlk_fallback");
    let game = root.join("game");
    let docs = root.join("docs");

    // Disabled add-in has a higher-priority numeric slot than core, containing `core_en-us.tlk`.
    write(
        &docs.join("Settings/AddIns.xml"),
        br#"<AddInsList><AddInItem UID="dao_disabled" Name="Disabled" Enabled="0" Priority="100" /></AddInsList>"#,
    );
    write(
        &game.join("Addins/dao_disabled/core/data/talktables/core_en-us.tlk"),
        b"disabled_tlk",
    );
    write(
        &game.join("packages/core/data/talktables/core_en-us.tlk"),
        b"core_en_us_tlk",
    );

    let index = InstallIndex::build_with_options(
        &game,
        Some(&docs),
        Options {
            language: "fr-fr".to_owned(),
            ..Options::default()
        },
    )
    .unwrap();
    assert!(index.has_text_copy("core_en-us.tlk"));
    assert_eq!(index.read_text_copy("core_en-us.tlk").unwrap(), b"core_en_us_tlk");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn whole_uses_documents_shadowing_addin() {
    let root = temp_dir("shadow");
    let game = root.join("game");
    let docs = root.join("docs");
    write(
        &docs.join("Settings/AddIns.xml"),
        br#"<AddInsList>
        <AddInItem UID="DLC" ExtendedModuleUID="Single Player" Priority="200" Enabled="1"><Type>1</Type></AddInItem>
    </AddInsList>"#,
    );
    let plain = make_erf(erf::Version::V20, 0, &[("probe.ncs", b"plain")]);
    let encrypted = make_erf(erf::Version::V22, 2 << 4, &[("probe.ncs", b"cipher")]);
    for readable in [true, false] {
        let path = "AddIns/dlc/module/data/dlc.erf";
        write(&game.join(path), if readable { &encrypted } else { &plain });
        write(&docs.join(path), if readable { &plain } else { &encrypted });
        let index = InstallIndex::build(&game, Some(&docs), None, None).unwrap();
        assert_eq!(index.has("probe.ncs"), readable);
        assert_eq!(index.whole("DlC"), readable);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn file_rejects_inactive_only_movies() {
    let root = temp_dir("movies");
    let game = root.join("game");
    let docs = root.join("docs");
    write(
        &docs.join("Settings/AddIns.xml"),
        br#"<AddInsList>
        <AddInItem UID="disabled" ExtendedModuleUID="Single Player" Priority="200" Enabled="0"/>
        <AddInItem UID="other" ExtendedModuleUID="Elsewhere" Priority="200" Enabled="1"/>
    </AddInsList>"#,
    );
    for uid in ["disabled", "other"] {
        write(
            &game.join(format!("AddIns/{uid}/module/data/movies/{uid}.bik")),
            b"movie",
        );
    }
    write(&game.join("packages/core/locale/fr-fr/foreign.bik"), b"movie");
    let index = InstallIndex::build(&game, Some(&docs), None, None).unwrap();
    let names = ["disabled.bik", "other.bik", "foreign.bik"];
    for name in names {
        assert!(index.find(name).is_some() && !index.has(name));
    }
    assert_eq!(names.map(|name| index.file(name)), [None, None, None]);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn archived_override_does_not_shadow_loose_movie_overlay() {
    let root = temp_dir("movie_overlay");
    let game = root.join("game");
    let docs = root.join("docs");
    let folder = root.join("mod");
    let loose = docs.join("packages/core/override/Intro.bik");
    write(&game.join("packages/core/data/intro.bik"), b"base");
    write(&folder.join("intro.bik"), b"mod");
    write(
        &game.join("packages/core/override/movie.erf"),
        &make_erf(erf::Version::V20, 0, &[("intro.bik", b"archive")]),
    );
    let build = || {
        let index = crate::Index::build(&game, Some(&docs), None).unwrap();
        index.add_override_folder("movie", &folder);
        index
    };
    let index = build();
    assert_eq!(index.read("intro.bik").unwrap(), b"archive");
    assert_eq!(index.file("INTRO.bik"), Some(folder.join("intro.bik")));
    write(&loose, b"user");
    assert_eq!(build().file("intro.bik"), Some(loose));
    fs::remove_dir_all(root).unwrap();
}

fn with_addin(attributes: &str, check: impl FnOnce(&InstallIndex)) {
    let root = temp_dir("xml");
    let game = root.join("game");
    let docs = root.join("docs");
    let xml = format!(
        r#"<AddInsList><AddInItem UID="dlc" Name="Content" Format="1" {attributes}>
        <Title DefaultText="Content"><en-us>Content</en-us></Title>
        <Version>1.0</Version><Type>2</Type></AddInItem></AddInsList>"#
    );
    write(&docs.join("Settings/AddIns.xml"), xml.as_bytes());
    write(&game.join("AddIns/dlc/module/data/probe.gda"), b"dlc");
    let index = InstallIndex::build(&game, Some(&docs), None, None).unwrap();
    check(&index);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn legacy_module_attributes_mount_matching_addin() {
    for attrs in [
        r#"ExtendedModuleUID="" ExtendedModuleName="Single Player" ModuleName="Other""#,
        r#"ModuleName="Single Player""#,
    ] {
        with_addin(&format!(r#"{attrs} Enabled="1" Priority="200""#), |index| {
            assert!(index.has("probe.gda"), "{attrs}");
        });
    }
}

#[test]
fn addin_numeric_attributes_follow_atoi() {
    with_addin(
        r#"ExtendedModuleUID="Single Player" Enabled=" 1" Priority=" +200 " State=" 2" BioWare=" 1""#,
        |index| {
            let item = &index.addins()[0];
            assert_eq!((item.enabled, item.priority, item.bioware), (true, 200, true));
            assert!(index.has("probe.gda"));
        },
    );
}

#[test]
fn missing_priority_does_not_mount_incomplete_addin() {
    with_addin(r#"ExtendedModuleUID="Single Player" Enabled="1" State="2""#, |index| {
        // `IsComplete` (0x005EE150): no priority, no record.
        assert_eq!(index.addins().len(), 0);
        assert!(!index.has("probe.gda"));
        assert!(!index.whole("dlc"));
    });
}

#[test]
fn audit_save_empty_archive_entry_yields_to_core() {
    // ResourceSource::Find 0x004E6880 rejects length zero. FindResource 0x004C5C80 keeps walking.
    let game = temp_dir("empty_override");
    write(
        &game.join("packages/core/override/patch.erf"),
        &make_erf(erf::Version::V20, 0, &[("rules.gda", b"")]),
    );
    write(&game.join("packages/core/data/rules.gda"), b"base");
    let index = InstallIndex::build(&game, None, None, None).unwrap();
    assert_eq!(index.read("rules.gda").unwrap(), b"base");
}

#[test]
fn audit_save_invalid_loose_name_is_never_registered() {
    // DirectorySource::Add 0x004D01E0 calls IsValidResourceName 0x004C55F0 before insertion.
    let game = temp_dir("invalid_name");
    write(&game.join("packages/core/override/bad!.gda"), b"mod");
    let index = InstallIndex::build(&game, None, None, None).unwrap();
    assert!(!index.has("bad!.gda"));
}

#[test]
fn audit_save_equal_rank_sources_compare_original_case() {
    // ComesBefore 0x004E6660 and ECString::operator< 0x00414600 order later source names first.
    let game = temp_dir("source_case");
    write(&game.join("packages/core/override/Zed/value.gda"), b"Z");
    write(&game.join("packages/core/override/abc/value.gda"), b"a");
    let index = InstallIndex::build(&game, None, None, None).unwrap();
    assert_eq!(index.read("value.gda").unwrap(), b"a");
}

#[test]
fn audit_save_incompatible_addin_never_supplies_module_resources() {
    // LoadAddIns 0x005FA760 disables incompatible records (CheckGameVersion
    // 0x005EDDE0), then MountResources 0x005EF460 tests compatibility again.
    let root = temp_dir("incompatible_addin");
    let game = root.join("game");
    let docs = root.join("docs");
    write(
        &docs.join("Settings/AddIns.xml"),
        br#"<AddInsList><AddInItem UID="dlc" Name="Content" Format="1" ExtendedModuleUID="Single Player" Enabled="1" Priority="200" State="2">
        <Title DefaultText="Content"><en-us>Content</en-us></Title>
        <Version>1.0</Version><GameVersion>99.0</GameVersion><Type>2</Type></AddInItem></AddInsList>"#,
    );
    write(&game.join("AddIns/dlc/module/data/probe.gda"), b"dlc");
    write(&game.join("packages/core/data/probe.gda"), b"core");
    let index = InstallIndex::build(&game, Some(&docs), None, None).unwrap();
    assert_eq!(index.read("probe.gda").unwrap(), b"core");
}

#[test]
fn proof_addins_requires_the_list_root() {
    // AddInsManager::LoadAddIns (0x005FA760) returns false before processing
    // AddInItem children if the document element is not AddInsList.
    let game = temp_dir("wrong_root");
    let xml = br#"<Other><AddInItem UID="extra" Format="1" Priority="1" Enabled="1"
        ExtendedModuleUID="Single Player"><Type>2</Type></AddInItem></Other>"#;
    write(&game.join("Settings/AddIns.xml"), xml);
    write(&game.join("AddIns/extra/module/data/quest.ncs"), b"extension");
    let index = InstallIndex::build(&game, Some(&game), None, None).unwrap();
    assert_eq!(index.addins().len(), 0);
    let mounted = index.has("quest.ncs");
    fs::remove_dir_all(game).unwrap();
    assert!(!mounted, "quest.ncs mounted from a rejected list");
}

#[test]
fn an_imported_items_name_resolves_from_an_inactive_campaigns_talk_table() {
    // Improvement over the exe (cb02f63b0): `CTlkTable::GetString` (0x004E4990) searches only the loaded tables, the
    // active campaign's, so an Origins item imported into a standalone DLC campaign shows no name in vanilla. Paragon
    // looks a missing id up in the enabled inactive campaigns' tables after the loaded ones.
    let game = temp_dir("imported_tlk");
    let origins = paragon_formats::tlk::encode(&[(73, Some("Origins item"))]);
    write(
        &game.join("modules/single player/data/singleplayer_en-us.tlk"),
        &origins,
    );
    fs::create_dir_all(game.join("modules/dlc_mod/data")).unwrap();
    let index = crate::Index::build_for_campaign(&game, None, None, "dlc_mod").unwrap();
    let strings = crate::Strings::load(&index).unwrap();
    fs::remove_dir_all(game).unwrap();
    assert_eq!(strings.lookup(73).as_deref(), Some("Origins item"));
}

#[test]
fn proof_override_source_names_are_compared_with_case() {
    // ResourceSource::ComesBefore (0x004E6660) uses ECString::operator< (0x00414600)
    // on source names. AddSource (0x004C7EA0) puts the later name first.
    let game = temp_dir("source_case");
    write(&game.join("packages/core/override/Zed/quest.ncs"), b"Zed");
    write(&game.join("packages/core/override/alpha/quest.ncs"), b"alpha");
    let index = InstallIndex::build(&game, None, None, None).unwrap();
    let found = index.read("QUEST.NCS").unwrap();
    fs::remove_dir_all(game).unwrap();
    assert_eq!(String::from_utf8(found).unwrap(), "alpha");
}

#[test]
fn proof_loose_resource_name_validation_precedes_listing() {
    // DirectorySource::Add (0x004D01E0) calls IsValidResourceName (0x004C55F0)
    // before inserting anything. '+' is not an accepted character.
    let game = temp_dir("loose_names");
    write(&game.join("packages/core/override/abi_+old.gda"), b"backup");
    write(&game.join("packages/core/data/abi_base.gda"), b"original");
    let index = crate::Index::from_install(InstallIndex::build(&game, None, None, None).unwrap());
    assert!(!index.has("abi_+old.gda"));
    let parts = index.prefix_files("abi_").unwrap();
    fs::remove_dir_all(game).unwrap();
    assert_eq!(parts, ["abi_base.gda"]);
}

#[test]
fn proof_zero_length_override_is_listed_but_skipped_on_read() {
    // ResourceSource::ListNames (0x004E6A90) lists an archive's empty entry, but its Find (0x004E6880) returns null
    // for it, so ResMan::FindResource (0x004C5C80) continues the walk. A folder's DirectorySource::Find (0x004CF010)
    // has no such test: an empty loose file is found.
    let game = temp_dir("zero_length");
    let empty = make_erf(erf::Version::V20, 0, &[("quest.ncs", b""), ("empty.ncs", b"")]);
    write(&game.join("packages/core/override/patch.erf"), &empty);
    write(&game.join("packages/core/override/loose.ncs"), b"");
    write(&game.join("packages/core/data/quest.ncs"), b"base");
    write(&game.join("packages/core/data/loose.ncs"), b"base");
    let index = InstallIndex::build(&game, None, None, None).unwrap();
    assert!(!index.has("empty.ncs"));
    assert_eq!(
        index.files_where(false, |name| name.ends_with(".ncs")),
        ["loose.ncs", "empty.ncs", "quest.ncs"]
    );
    assert_eq!(index.read("loose.ncs").unwrap(), b"");
    let found = index.read("quest.ncs").unwrap();
    fs::remove_dir_all(game).unwrap();
    assert_eq!(String::from_utf8(found).unwrap(), "base");
}

#[test]
fn proof_addin_subfolder_fallback_is_per_mount() {
    // MountResources (0x005EF460) calls AddFolderSource (0x005ECB30) separately for each
    // module folder. A profile override does not satisfy the request for module/data.
    let root = temp_dir("addin_sources");
    let game = root.join("game");
    let docs = root.join("docs");
    let xml = br#"<AddInsList><AddInItem UID="extra" Format="1" Priority="1" Enabled="1"
        ExtendedModuleUID="Single Player"><Title DefaultText="Extra"/><Type>2</Type>
        <Version>1.0</Version></AddInItem></AddInsList>"#;
    write(&docs.join("Settings/AddIns.xml"), xml);
    write(&docs.join("AddIns/extra/module/override/other.ncs"), b"profile");
    write(&game.join("AddIns/extra/module/override/shadowed.ncs"), b"hidden");
    write(&game.join("AddIns/extra/module/data/quest.ncs"), b"extension");
    write(&game.join("modules/single player/data/quest.ncs"), b"base");
    let index = InstallIndex::build(&game, Some(&docs), None, None).unwrap();
    assert!(!index.has("shadowed.ncs"));
    assert_eq!(index.read("other.ncs").unwrap(), b"profile");
    let found = index.read("quest.ncs").unwrap();
    fs::remove_dir_all(root).unwrap();
    assert_eq!(String::from_utf8(found).unwrap(), "extension");
}

#[test]
fn proof_addin_version_gates_resource_mounts() {
    // LoadAddIns (0x005FA760) disables records that fail CheckGameVersion (0x005EDDE0)
    // before MountResources (0x005EF460) can mount their module folders.
    let root = temp_dir("version_gate");
    let game = root.join("game");
    let docs = root.join("docs");
    let xml = br#"<AddInsList><AddInItem UID="future" Format="1" Priority="1" Enabled="1"
        ExtendedModuleUID="Single Player"><Title DefaultText="Future"/><Type>2</Type>
        <Version>1.0</Version><GameVersion>2.00</GameVersion></AddInItem></AddInsList>"#;
    write(&docs.join("Settings/AddIns.xml"), xml);
    write(&game.join("AddIns/future/module/data/quest.ncs"), b"future");
    write(&game.join("modules/single player/data/quest.ncs"), b"base");
    let index = InstallIndex::build(&game, Some(&docs), None, None).unwrap();
    assert!(!index.talk_table_stems().iter().any(|s| s.starts_with("future")));
    assert!(!index.whole("future"));
    let found = index.read("quest.ncs").unwrap();
    fs::remove_dir_all(root).unwrap();
    assert_eq!(String::from_utf8(found).unwrap(), "base");
}

#[test]
fn proof_core_texture_patch_precedes_campaign_patch() {
    // EclipseGame::SetTextureQuality (0x00402E30) mounts patch_high at 50001, ahead of
    // LoadModuleResources (0x005FCE80) campaign patch at 50002, behind campaign override at 50000.
    let game = temp_dir("texture_patch");
    write(&game.join("packages/core/textures/patch_high/robe.dds"), b"high");
    write(&game.join("packages/core/textures/patch_medium/robe.dds"), b"medium");
    write(&game.join("modules/single player/patch/robe.dds"), b"campaign");
    let index = InstallIndex::build(&game, None, None, None).unwrap();
    let found = index.read("robe.dds").unwrap();
    let medium = InstallIndex::build_with_options(
        &game,
        None,
        Options {
            textures: "medium".into(),
            ..Options::default()
        },
    )
    .unwrap();
    assert_eq!(medium.read("robe.dds").unwrap(), b"medium");
    fs::remove_dir_all(game).unwrap();
    assert_eq!(String::from_utf8(found).unwrap(), "high");
}

#[test]
fn proof_documents_patch_locale_data_and_module_override_win() {
    // ECResMan::SetUpSources (0x0040DFF0) mounts WRITE_PATCH, WRITE_LOCALE and WRITE_DATA at
    // 20005..=20007. LoadModuleResources (0x005FCE80) mounts WRITE_MODULES override at 20000.
    let root = temp_dir("writable_sources");
    let game = root.join("game");
    let docs = root.join("docs");
    let probes = [
        ("packages/core/patch", "patch.ncs"),
        ("packages/core/locale/en-us", "loc.tlk"),
        ("packages/core/data", "data.gda"),
        ("modules/single player/override", "area.are"),
        ("modules/single player/patch", "script.ncs"),
        ("modules/single player/locale/en-us", "talk.tlk"),
        ("modules/single player/data", "camp.gda"),
        ("modules/single player/toolset", "tool.ncs"),
        ("modules/single player", "root.ncs"),
    ];
    for (folder, name) in probes {
        write(&docs.join(folder).join(name), b"profile");
        write(&game.join("modules/single player/data").join(name), b"game");
    }
    let index = InstallIndex::build(&game, Some(&docs), None, None).unwrap();
    let found = probes.map(|(_, name)| String::from_utf8(index.read(name).unwrap()).unwrap());
    fs::remove_dir_all(root).unwrap();
    assert!(found.iter().all(|f| f == "profile"), "{found:?}");
}

#[test]
fn proof_registered_rim_is_not_yet_a_source() {
    // DirectorySource::Scan (0x004CF690) registers a RIM (0x004C7B00). Only LoadRim (0x004C8550)
    // opens its entries. This name is outside LoadCoreRimFiles (0x00402100).
    let game = temp_dir("rim_registration");
    let rim = make_erf(
        erf::Version::V20,
        0,
        &[("probe.gda", b"inactive"), ("ghost.ncs", b"no")],
    );
    write(&game.join("packages/core/data/unused_area.rim"), &rim);
    write(&game.join("modules/inactive/data/unused_area.arl"), b"unmounted");
    write(&game.join("packages/core/data/probe.gda"), b"active");
    let index = InstallIndex::build(&game, None, None, None).unwrap();
    assert!(!index.has("ghost.ncs"));
    assert!(!index.names().any(|n| n == "ghost.ncs"));
    assert!(index.read("ghost.ncs").is_err());
    let found = index.read("probe.gda").unwrap();
    fs::remove_dir_all(game).unwrap();
    assert_eq!(String::from_utf8(found).unwrap(), "active");
}

#[test]
fn rim_registration_chooses_one_directory_before_access_to_entries() {
    let game = temp_dir("rim_winner");
    let old = make_erf(erf::Version::V20, 0, &[("removed.ncs", b"old")]);
    let current = make_erf(erf::Version::V20, 0, &[("script.ncs", b"mounted")]);
    write(&game.join("packages/core/data/designerscripts.rim"), &old);
    write(&game.join("packages/core/patch/DesignerScripts.RIM"), &current);
    write(&game.join("packages/core/data/script.ncs"), b"loose");
    let index = InstallIndex::build(&game, None, None, None).unwrap();
    assert!(!index.has("removed.ncs"));
    assert_eq!(index.read("script.ncs").unwrap(), b"mounted");
    assert_eq!(index.files_where(false, |name| name.ends_with(".ncs")), ["script.ncs"]);
    fs::remove_dir_all(game).unwrap();
}

#[test]
fn cif_tree_requests_named_rims_and_layout_reads_reach_rooms_tiles_and_gpu_companions() {
    use paragon_formats::gff4::{LIST, Type};
    use paragon_formats::gff4_writer::{FieldSpec as Field, Writer};

    let game = temp_dir("rim_tree");
    let mut w = Writer::new("CIF ", "V0.1");
    let leaf = w.add_template("RIM ", &[Field::typed(3291, Type::String, LIST)]);
    let parent = w.add_template("RIM ", &[Field::of_struct(3292, leaf, LIST)]);
    let root = w.root("CMPN", &[Field::of_struct(3290, parent, 0)]);
    let tree = w.child(root, 3290);
    let node = w.structs(tree, 3292, 1)[0];
    w.strings(node, 3291, &["QuestGroup"]);
    write(&game.join("modules/single player/singleplayer.cif"), &w.save());
    write(&game.join("packages/core/env/valley.arl"), b"layout");
    let archives = [
        ("questgroup", "quest.dlg"),
        ("valley_20", "room.rml"),
        ("valley_2_-1_0.gpu", "tile.dds"),
        ("chargen.gpu", "face.dds"),
        ("summonwolf", "wolf.utc"),
        ("moduleglobal", "camp.ncs"),
    ];
    for (stem, entry) in archives {
        write(
            &game.join(format!("packages/core/data/{stem}.rim")),
            &make_erf(erf::Version::V20, 0, &[(entry, stem.as_bytes())]),
        );
    }
    let index = InstallIndex::build(&game, None, None, None).unwrap();
    for (stem, entry) in archives {
        assert_eq!(index.read(entry).unwrap(), stem.as_bytes());
    }
    let index = InstallIndex::build_with_options(
        &game,
        None,
        Options {
            campaign: String::new(),
            ..Options::default()
        },
    )
    .unwrap();
    assert!(!index.has("quest.dlg"));
    assert!(!index.has("camp.ncs"));
    fs::remove_dir_all(game).unwrap();
}

/// Improvement over the exe (bf457d991): with no AddIns.xml in the profile, the install's `__support/userdocs` list is
/// read (where the exe's `CreateDefaultAddInsXml` 0x005F16C0 makes an empty one), so a player without the installer's
/// Documents folder still gets the DLC the install holds. Its items pass the exe's own load: one needing a newer game
/// (`CheckGameVersion` 0x005EDDE0), one with no type (`IsComplete` 0x005EE150) and one with no folder
/// (`AddParsedEntry` 0x005FA590) mount nothing.
#[test]
fn userdocs_add_ins_mount_through_the_managers_own_checks() {
    let game = temp_dir("userdocs_checks");
    write(
        &game.join("__support/userdocs/AddIns.xml"),
        br#"<AddInsList>
        <AddInItem UID="good" ExtendedModuleUID="" Priority="200" Enabled="1" Format="1"><Type>1</Type></AddInItem>
        <AddInItem UID="later" ExtendedModuleUID="" Priority="201" Enabled="1" Format="1"><Type>1</Type>
            <GameVersion>99.0</GameVersion></AddInItem>
        <AddInItem UID="untyped" ExtendedModuleUID="" Priority="202" Enabled="1" Format="1"/>
        <AddInItem UID="absent" ExtendedModuleUID="" Priority="203" Enabled="1" Format="1"><Type>1</Type></AddInItem>
        </AddInsList>"#,
    );
    for uid in ["good", "later", "untyped"] {
        write(&game.join(format!("AddIns/{uid}/core/data/{uid}.gda")), uid.as_bytes());
    }
    let index = InstallIndex::build(&game, None, None, None).unwrap();
    let kept: Vec<_> = index.addins().iter().map(|r| (r.uid.as_str(), r.enabled)).collect();
    let mounted = ["good", "later", "untyped"].map(|uid| index.has(&format!("{uid}.gda")));
    fs::remove_dir_all(game).unwrap();
    assert_eq!(kept, [("good", true), ("later", false)]);
    assert_eq!(mounted, [true, false, false]);
}
