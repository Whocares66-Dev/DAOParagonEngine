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
    let invalid = [
        long.as_str(),
        "noextension",
        ".gda",
        "notes.json",
        "café.gda",
        "a+b.gda",
        "bad!.gda",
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

/// Intentional improvement over vanilla (`docs/DIFFERENCES.md`): a loose file whose name is over 32 characters
/// (`IsValidResourceName` 0x004C55F0 refuses it) is found.
#[test]
fn a_loose_file_with_a_long_name_is_found() {
    let game = temp_dir("long_loose_name");
    let name = "p_darkspawn_barricade_01d_pbr_normalgl_p_darkspawn_barricade_01n.dds";
    write(&game.join("packages/core/override").join(name), b"loose");
    let index = InstallIndex::build(&game, None, None, None).unwrap();
    let found = index.read(name);
    drop(index);
    fs::remove_dir_all(game).unwrap();
    assert_eq!(found.unwrap(), b"loose");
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

/// An add-in `AddIns.xml` has disabled shall read whole where every copy of it is readable, as one enabled does, and
/// not where a copy is not: a record's authorization is apart from its being enabled (`AddParsedEntry` 0x005FA590),
/// while its resources stay unmounted until it is enabled (`MountResources` 0x005EF460).
#[test]
fn whole_is_apart_from_an_add_ins_being_enabled() {
    let plain = make_erf(erf::Version::V20, 0, &[("probe.ncs", b"plain")]);
    let encrypted = make_erf(erf::Version::V22, 2 << 4, &[("probe.ncs", b"cipher")]);
    for (enabled, readable) in [(false, true), (true, true), (false, false), (true, false)] {
        let root = temp_dir("whole_disabled");
        let game = root.join("game");
        let docs = root.join("docs");
        let xml = format!(
            r#"<AddInsList><AddInItem UID="DLC" ExtendedModuleUID="Single Player" Priority="200" Enabled="{}">
            <Type>1</Type></AddInItem></AddInsList>"#,
            u8::from(enabled)
        );
        write(&docs.join("Settings/AddIns.xml"), xml.as_bytes());
        write(
            &game.join("AddIns/dlc/module/data/dlc.erf"),
            if readable { &plain } else { &encrypted },
        );
        let index = InstallIndex::build(&game, Some(&docs), None, None).unwrap();
        assert_eq!(index.addins()[0].enabled, enabled);
        assert_eq!(index.whole("dlc"), readable, "enabled {enabled}");
        assert_eq!(index.has("probe.ncs"), enabled && readable, "enabled {enabled}");
        fs::remove_dir_all(root).unwrap();
    }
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
    // The record is disabled, which keeps its folders unmounted; its files are all readable all the same.
    assert!(!index.addins()[0].enabled);
    assert!(index.whole("future"));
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

#[test]
fn offers_walk_documents_shadow_per_mount_and_filter_subfolders_vo_textures_and_campaign() {
    let root = temp_dir("offers_full");
    let game = root.join("game");
    let docs = root.join("docs");

    let offers_xml = br#"<OfferList>
        <OfferItem UID="DAO_O_MAIN" Priority="100" Presentation="1">
            <Price>0</Price><Type>1</Type><GameVersion>1.0</GameVersion>
        </OfferItem>
        <OfferItem UID="DAO_O_OTHER" ExtendedModuleUID="other_camp" Priority="200" Presentation="1">
            <Price>100</Price><Type>1</Type><GameVersion>1.0</GameVersion>
        </OfferItem>
        <OfferItem UID="DAO_O_TYPE0" ExtendedModuleUID="Single Player" Priority="250" Presentation="1">
            <Price>0</Price><Type>0</Type><GameVersion>1.0</GameVersion>
        </OfferItem>
        <OfferItem UID="DAO_O_FUTURE" ExtendedModuleUID="Single Player" Priority="300" Presentation="1">
            <Price>0</Price><Type>1</Type><GameVersion>99.0</GameVersion>
        </OfferItem>
        <OfferItem UID="DAO_O_BAD" ExtendedModuleUID="Single Player" Priority="400" Presentation="1">
            <Type>1</Type>
        </OfferItem>
    </OfferList>"#;
    write(&docs.join("Settings/offers.xml"), offers_xml);

    // Documents/Offers is walked and shadows Game/Offers per mount.
    write(&docs.join("Offers/dao_o_main/module/data/only_docs.gda"), b"docs_mod");
    write(&docs.join("Offers/dao_o_main/core/override/win.gda"), b"docs_ovr");
    write(&game.join("Offers/dao_o_main/core/override/shadowed.gda"), b"game_ovr");
    write(&game.join("Offers/dao_o_main/core/data/game_data.gda"), b"game_data");
    // Offer core/ root mounts non-recursively; data_tools/arttools.erf and module/textures/ are excluded. The
    // profile's core/ holds only a folder, so taken alone it opens no source (DirectorySource::Scan 0x004CF690
    // answers false) and the install's core/ root is the one mounted.
    write(&game.join("Offers/dao_o_main/core/core_root.dds"), b"core_root");
    write(
        &game.join("Offers/dao_o_main/core/data_tools/arttools.erf"),
        &make_erf(erf::Version::V20, 0, &[("art_tool.gda", b"tool")]),
    );
    write(
        &game.join("Offers/dao_o_main/module/textures/high/mod_tex.dds"),
        b"mod_tex",
    );
    // VO filtering stops ru-ru from overriding en-us.
    write(&game.join("Offers/dao_o_main/module/audio/vo/en-us/vo/levi.fsb"), b"en");
    write(&game.join("Offers/dao_o_main/module/audio/vo/ru-ru/vo/levi.fsb"), b"ru");
    // `OfferManager::LoadOffers` (0x004A3D40) clears `offersLoaded = 0` before calling
    // `RegisterAddInSources` (0x0049AA90) -> `ApplyTextureQuality` (0x00498DC0), which guards on
    // `if (offersLoaded)`, so offer `core/textures/<q>` and `patch_<q>` folders are never mounted.
    write(&game.join("Offers/dao_o_main/core/textures/high/armor.dds"), b"high");
    write(
        &game.join("Offers/dao_o_main/core/textures/patch_high/armor.dds"),
        b"patch_high",
    );
    write(
        &game.join("Offers/dao_o_main/core/textures/medium/med_only.dds"),
        b"med",
    );
    write(&game.join("Offers/dao_o_type0/core/textures/high/type0_tex.dds"), b"t0");
    write(&game.join("Offers/dao_o_type0/dao_o_type0/type0_body.gda"), b"t0_body");
    // Offer extending another campaign: core mounts everywhere, module only for that campaign.
    write(&game.join("Offers/dao_o_other/core/data/other_core.gda"), b"other_core");
    write(&game.join("Offers/dao_o_other/module/data/other_mod.gda"), b"other_mod");
    // Incompatible offer: root icon mounts per LoadOffers before CheckGameVersion, core/module do not.
    write(&game.join("Offers/dao_o_future/future_icon.dds"), b"icon");
    write(&game.join("Offers/dao_o_future/core/data/future.gda"), b"future");
    // Incomplete offer (no <Price>): nothing mounts.
    write(&game.join("Offers/dao_o_bad/core/data/bad.gda"), b"bad");

    let sp = InstallIndex::build(&game, Some(&docs), None, None).unwrap();
    assert_eq!(sp.read("only_docs.gda").unwrap(), b"docs_mod");
    assert_eq!(sp.read("win.gda").unwrap(), b"docs_ovr");
    assert!(!sp.has("shadowed.gda"));
    assert_eq!(sp.read("game_data.gda").unwrap(), b"game_data");
    assert_eq!(sp.read("core_root.dds").unwrap(), b"core_root");
    assert!(!sp.has("art_tool.gda"));
    assert!(!sp.has("mod_tex.dds"));
    assert_eq!(sp.read("levi.fsb").unwrap(), b"en");
    assert!(!sp.has("armor.dds"));
    assert!(!sp.has("med_only.dds"));
    assert!(!sp.has("type0_tex.dds"));
    assert_eq!(sp.read("type0_body.gda").unwrap(), b"t0_body");
    assert_eq!(sp.read("other_core.gda").unwrap(), b"other_core");
    assert!(!sp.has("other_mod.gda"));
    assert_eq!(sp.read("future_icon.dds").unwrap(), b"icon");
    assert!(!sp.has("future.gda"));
    assert!(!sp.has("bad.gda"));

    let other = InstallIndex::build_with_options(
        &game,
        Some(&docs),
        Options {
            campaign: "other_camp".into(),
            ..Options::default()
        },
    )
    .unwrap();
    assert_eq!(other.read("other_mod.gda").unwrap(), b"other_mod");
    assert!(!other.has("only_docs.gda"));

    // Non-<OfferList> root is rejected by OfferManager::LoadOffers (0x004A3D40).
    write(
        &docs.join("Settings/offers.xml"),
        br#"<Other>
            <OfferItem UID="DAO_O_MAIN" Priority="100" Presentation="1"><Price>0</Price><Type>1</Type></OfferItem>
        </Other>"#,
    );
    let rejected = InstallIndex::build(&game, Some(&docs), None, None).unwrap();
    assert!(!rejected.has("game_data.gda"));

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn addin_core_mounts_patch_textures_and_rejects_core_root_and_module_textures() {
    let root = temp_dir("addin_textures");
    let game = root.join("game");
    let docs = root.join("docs");

    write(
        &docs.join("Settings/AddIns.xml"),
        br#"<AddInsList>
            <AddInItem UID="dlc_tex" ExtendedModuleUID="Single Player" Priority="100" Enabled="1" Format="1">
                <Type>1</Type>
            </AddInItem>
        </AddInsList>"#,
    );
    write(&game.join("Addins/dlc_tex/core/textures/high/shield.dds"), b"high");
    write(
        &game.join("Addins/dlc_tex/core/textures/patch_high/shield.dds"),
        b"patch_high",
    );
    write(
        &game.join("Addins/dlc_tex/core/textures/patch_high/only_patch.dds"),
        b"patch_only",
    );
    write(&game.join("Addins/dlc_tex/core/textures/medium/med_only.dds"), b"med");
    write(&game.join("Addins/dlc_tex/core/stray_core_root.dds"), b"core_root");
    write(
        &game.join("Addins/dlc_tex/module/textures/high/stray_mod_tex.dds"),
        b"mod_tex",
    );
    write(&game.join("Addins/dlc_tex/module/dlc_tex.cif"), b"cif");

    let index = InstallIndex::build(&game, Some(&docs), None, None).unwrap();
    assert_eq!(index.read("shield.dds").unwrap(), b"patch_high");
    assert_eq!(index.read("only_patch.dds").unwrap(), b"patch_only");
    assert!(!index.has("med_only.dds"));
    assert!(!index.has("stray_core_root.dds"));
    assert!(!index.has("stray_mod_tex.dds"));
    assert_eq!(index.read("dlc_tex.cif").unwrap(), b"cif");

    fs::remove_dir_all(root).unwrap();
}

/// `AddInsManager::LoadAddIns` (0x005FA760) mounts every kept add-in record's root folder non-recursively before
/// `CheckGameVersion` and regardless of `enabled` so `<Image>` resolves, while `ApplyChanges` (0x005F4610) and
/// `MountResources` (0x005EF460) leave deeper subfolders unmounted when `!enabled`.
#[test]
fn disabled_and_incompatible_addins_mount_root_non_recursively_only() {
    let root = temp_dir("addin_disabled_root");
    let game = root.join("game");
    let docs = root.join("docs");

    write(
        &docs.join("Settings/AddIns.xml"),
        br#"<AddInsList>
            <AddInItem UID="dlc_dis" ExtendedModuleUID="Single Player" Priority="100" Enabled="0" Format="1">
                <Type>1</Type><GameVersion>1.0</GameVersion>
            </AddInItem>
            <AddInItem UID="dlc_future" ExtendedModuleUID="Single Player" Priority="200" Enabled="1" Format="1">
                <Type>1</Type><GameVersion>99.0</GameVersion>
            </AddInItem>
        </AddInsList>"#,
    );
    write(&game.join("AddIns/dlc_dis/dis_icon.dds"), b"dis_icon");
    write(
        &game.join("AddIns/dlc_dis/root_pack.erf"),
        &make_erf(erf::Version::V20, 0, &[("root_archived.gda", b"arch")]),
    );
    write(&game.join("AddIns/dlc_dis/core/data/dis_core.gda"), b"dis_core");
    write(&game.join("AddIns/dlc_dis/module/data/dis_mod.ncs"), b"dis_mod");
    write(&game.join("AddIns/dlc_future/future_icon.dds"), b"future_icon");
    write(
        &game.join("AddIns/dlc_future/core/data/future_core.gda"),
        b"future_core",
    );
    write(&game.join("AddIns/unregistered/unreg_icon.dds"), b"unreg_icon");

    let index = InstallIndex::build(&game, Some(&docs), None, None).unwrap();
    assert_eq!(index.read("dis_icon.dds").unwrap(), b"dis_icon");
    assert!(!index.has("root_archived.gda"));
    assert!(!index.has("dis_core.gda"));
    assert!(!index.has("dis_mod.ncs"));
    assert_eq!(index.read("future_icon.dds").unwrap(), b"future_icon");
    assert!(!index.has("future_core.gda"));
    assert!(!index.has("unreg_icon.dds"));

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn standalone_campaign_addin_checks_type_2_uses_module_priority_and_shadows_from_documents() {
    let root = temp_dir("standalone_type2");
    let game = root.join("game");
    let docs = root.join("docs");

    write(
        &docs.join("Settings/AddIns.xml"),
        br#"<AddInsList>
            <AddInItem UID="camp_dlc" ModuleName="NonEmptyLegacy" Priority="100" Enabled="1" Format="1">
                <Type>2</Type>
            </AddInItem>
            <AddInItem UID="ext_dlc" ExtendedModuleUID="camp_dlc" Priority="200" Enabled="1" Format="1">
                <Type>1</Type>
            </AddInItem>
            <AddInItem UID="not_camp" ExtendedModuleUID="" Priority="300" Enabled="1" Format="1">
                <Type>1</Type>
            </AddInItem>
        </AddInsList>"#,
    );
    write(&game.join("Addins/camp_dlc/module/data/camp.gda"), b"game_camp");
    write(&game.join("Addins/camp_dlc/module/data/shared.gda"), b"camp_shared");
    write(&game.join("Addins/ext_dlc/module/data/shared.gda"), b"ext_shared");
    write(&game.join("Addins/not_camp/module/data/nope.gda"), b"type1");
    write(&game.join("packages/core/data/camp.gda"), b"core_camp");
    write(&game.join("modules/camp_dlc/data/shadowed_mod.gda"), b"from_modules");

    let opts = |campaign: &str| Options {
        campaign: campaign.into(),
        ..Options::default()
    };

    // Type 2 mounts at 50000..=50008 even with non-empty ModuleName: beats core (100005), yields to ext_dlc (19000),
    // and suppresses `modules/camp_dlc`.
    let camp = InstallIndex::build_with_options(&game, Some(&docs), opts("camp_dlc")).unwrap();
    assert_eq!(camp.read("camp.gda").unwrap(), b"game_camp");
    assert_eq!(camp.read("shared.gda").unwrap(), b"ext_shared");
    assert!(!camp.has("shadowed_mod.gda"));

    // Type 1 never mounts as a standalone campaign even with empty ExtendedModuleUID.
    let not_camp = InstallIndex::build_with_options(&game, Some(&docs), opts("not_camp")).unwrap();
    assert!(!not_camp.has("nope.gda"));

    // Whole-folder Documents shadowing per FindAddInFolder (0x005F0A90) + BuildModulePath (0x005D4550):
    // once Documents/AddIns/camp_dlc has files, only Documents's module/ mounts (still at 50000..=50008, behind
    // ext_dlc at 19000), and Game/Addins/camp_dlc/module/ is excluded, so its `camp.gda` gives way to core's.
    write(&docs.join("AddIns/camp_dlc/module/data/user_camp.gda"), b"docs_camp");
    write(&docs.join("AddIns/camp_dlc/module/data/shared.gda"), b"docs_shared");
    let shadowed = InstallIndex::build_with_options(&game, Some(&docs), opts("camp_dlc")).unwrap();
    assert_eq!(shadowed.read("user_camp.gda").unwrap(), b"docs_camp");
    assert_eq!(shadowed.read("camp.gda").unwrap(), b"core_camp");
    assert_eq!(shadowed.read("shared.gda").unwrap(), b"ext_shared");

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn talk_table_stems_strip_spaces_from_addins_offers_and_packages() {
    let root = temp_dir("tlk_spaces");
    let game = root.join("game");
    let docs = root.join("docs");

    write(
        &docs.join("Settings/AddIns.xml"),
        br#"<AddInsList>
            <AddInItem UID="My Add In" ExtendedModuleUID="Single Player" Priority="100" Enabled="1" Format="1">
                <Type>1</Type>
            </AddInItem>
        </AddInsList>"#,
    );
    write(
        &docs.join("Settings/offers.xml"),
        br#"<OfferList>
            <OfferItem UID="My Offer" ExtendedModuleUID="Single Player" Priority="100" Presentation="1">
                <Price>0</Price><Type>1</Type><GameVersion>1.0</GameVersion>
            </OfferItem>
            <OfferItem UID="Future Offer" ExtendedModuleUID="Single Player" Priority="200" Presentation="1">
                <Price>0</Price><Type>1</Type><GameVersion>99.0</GameVersion>
            </OfferItem>
        </OfferList>"#,
    );
    write(&game.join("Addins/My Add In/module/data/a.gda"), b"a");
    write(&game.join("packages/Core Pack 1/data/p.gda"), b"p");

    let mut w = paragon_formats::gff4_writer::Writer::new("CIF ", "V0.1");
    let root_s = w.root(
        "CIF ",
        &[paragon_formats::gff4_writer::FieldSpec::typed(
            17_124,
            paragon_formats::gff4::Type::String,
            paragon_formats::gff4::LIST,
        )],
    );
    w.strings(root_s, 17_124, &["Core Pack 1"]);
    write(&game.join("modules/single player/singleplayer.cif"), &w.save());

    let sp = InstallIndex::build(&game, Some(&docs), None, None).unwrap();
    assert_eq!(
        sp.talk_table_stems(),
        [
            "core",
            "myaddin_c",
            "myoffer_c",
            "corepack1",
            "myaddin",
            "myoffer",
            "singleplayer",
        ]
    );

    let other = InstallIndex::build_with_options(
        &game,
        Some(&docs),
        Options {
            campaign: "Other Camp".into(),
            ..Options::default()
        },
    )
    .unwrap();
    let fallback = other.fallback_talk_table_stems();
    assert!(fallback.contains(&"myaddin".to_owned()), "{fallback:?}");
    assert!(fallback.contains(&"myoffer".to_owned()), "{fallback:?}");
    assert!(fallback.contains(&"corepack1".to_owned()), "{fallback:?}");
    assert!(!fallback.contains(&"futureoffer".to_owned()), "{fallback:?}");

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn level_rim_priority_ranks_by_numeric_priority_against_regular_sources() {
    let game = temp_dir("level_rim_prio");
    write(&game.join("packages/core/data/wolf.utc"), b"core_wolf");
    write(&game.join("packages/core/override/override_wolf.utc"), b"override_wolf");
    write(
        &game.join("packages/core/data/summonwolf.rim"),
        &make_erf(
            erf::Version::V20,
            0,
            &[("wolf.utc", b"rim_wolf"), ("override_wolf.utc", b"rim_override_wolf")],
        ),
    );
    write(
        &game.join("packages/core/data/base.erf"),
        &make_erf(erf::Version::V20, 0, &[("face.dds", b"erf_face")]),
    );
    write(
        &game.join("packages/core/data/chargen.rim"),
        &make_erf(
            erf::Version::V20,
            0,
            &[("face.dds", b"rim_face"), ("loose_face.dds", b"rim_loose")],
        ),
    );
    write(&game.join("packages/core/data/loose_face.dds"), b"loose_face");

    let index = InstallIndex::build(&game, None, None, None).unwrap();
    // summonwolf.rim (prio 80) beats core/data (100005), yields to override (1).
    assert_eq!(index.read("wolf.utc").unwrap(), b"rim_wolf");
    assert_eq!(index.read("override_wolf.utc").unwrap(), b"override_wolf");
    // chargen.rim (100005, Kind::Rim) beats base.erf (100005, Kind::Erf), yields to loose folder (Kind::FolderRanked).
    assert_eq!(index.read("face.dds").unwrap(), b"rim_face");
    assert_eq!(index.read("loose_face.dds").unwrap(), b"loose_face");

    fs::remove_dir_all(game).unwrap();
}

#[test]
fn core_skip_names_non_recursive_archives_module_env_and_backslash_source_order() {
    let root = temp_dir("a26_12");
    let game = root.join("game");
    let docs = root.join("docs");

    write(
        &docs.join("Settings/AddIns.xml"),
        br#"<AddInsList>
            <AddInItem UID="dlc" ExtendedModuleUID="Single Player" Priority="100" Enabled="1" Format="1">
                <Type>1</Type>
            </AddInItem>
        </AddInsList>"#,
    );

    // g_resourceSourceSkipNames ("toolset", "resmetrics") applies only to direct children of core skip roots.
    write(
        &game.join("packages/core/data/resmetrics.erf"),
        &make_erf(erf::Version::V20, 0, &[("skipped_metrics.gda", b"skip")]),
    );
    write(&game.join("packages/core/data/toolset/skipped_tool.gda"), b"skip");
    write(&game.join("packages/core/data/sub/toolset/nested_ok.gda"), b"nested");
    write(
        &game.join("packages/core/override/resmetrics.erf"),
        &make_erf(erf::Version::V20, 0, &[("ovr_metrics.gda", b"ovr")]),
    );
    write(
        &game.join("Addins/dlc/core/data/resmetrics.erf"),
        &make_erf(erf::Version::V20, 0, &[("dlc_metrics.gda", b"dlc")]),
    );

    // Archives inside non-recursive folders are skipped by DirectorySource::Scan (0x004CF690).
    let stray_erf = make_erf(erf::Version::V20, 0, &[("non_rec.gda", b"nope")]);
    write(&game.join("packages/core/env/stray.erf"), &stray_erf);
    write(&game.join("modules/single player/stray.erf"), &stray_erf);
    write(&game.join("Addins/dlc/stray.erf"), &stray_erf);
    write(&game.join("Addins/dlc/module/stray.erf"), &stray_erf);

    // Base::Game module/env/ is not mounted by LoadModuleResources (0x005FCE80).
    write(&game.join("modules/single player/env/mod_env.gda"), b"unused");

    // DirectorySource::GetSortRank (0x004CF1B0): non-recursive module/ (rank 0) beats recursive module/data/ (rank 1)
    // at identical priority `base`.
    write(&game.join("Addins/dlc/module/rank_tie.gda"), b"non_recursive");
    write(&game.join("Addins/dlc/module/data/rank_tie.gda"), b"recursive");

    // Trailing `\` UTF-16 tie-breaking: `...\a\` ('\' = 0x5C) sorts after `...\a-b\` ('-' = 0x2D), so `a/` wins.
    write(&game.join("packages/core/override/a/slash_tie.gda"), b"a");
    write(&game.join("packages/core/override/a-b/slash_tie.gda"), b"a_dash_b");

    let index = InstallIndex::build(&game, Some(&docs), None, None).unwrap();
    assert!(!index.has("skipped_metrics.gda"));
    assert!(!index.has("skipped_tool.gda"));
    assert_eq!(index.read("nested_ok.gda").unwrap(), b"nested");
    assert_eq!(index.read("ovr_metrics.gda").unwrap(), b"ovr");
    assert_eq!(index.read("dlc_metrics.gda").unwrap(), b"dlc");
    assert!(!index.has("non_rec.gda"));
    assert!(!index.has("mod_env.gda"));
    assert_eq!(index.read("rank_tie.gda").unwrap(), b"non_recursive");
    assert_eq!(index.read("slash_tie.gda").unwrap(), b"a");

    fs::remove_dir_all(root).unwrap();
}

/// `CCModule::PreloadCifResources` (0x00602780) + `OfferManager::GetAddInUidsForModule` (0x0049F830):
/// `module_cif_names` returns enabled extending content add-in UIDs followed by extending content offer UIDs
/// ordered by ascending priority, and `rims::Loads::for_campaign` reads RIM trees from offer `.cif`s too.
#[test]
fn module_cif_names_appends_extending_content_offers_in_priority_order() {
    let root = temp_dir("module_cif_names_offers");
    let game = root.join("game");
    let docs = root.join("docs");

    write(
        &docs.join("Settings/AddIns.xml"),
        br#"<AddInsList>
            <AddInItem UID="DAO_PRC_CP_2" ExtendedModuleUID="Single Player" Priority="200" Enabled="1" Format="1">
                <Type>1</Type>
            </AddInItem>
            <AddInItem UID="DAO_PRC_CP_1" ExtendedModuleUID="Single Player" Priority="100" Enabled="1" Format="1">
                <Type>1</Type>
            </AddInItem>
            <AddInItem UID="DAO_PRC_DIS" ExtendedModuleUID="Single Player" Priority="50" Enabled="0" Format="1">
                <Type>1</Type>
            </AddInItem>
        </AddInsList>"#,
    );
    write(
        &docs.join("Settings/offers.xml"),
        br#"<OfferList>
            <OfferItem UID="DAO_PRC_OCP_2" ExtendedModuleUID="Single Player" Priority="200" Presentation="1">
                <Price>0</Price><Type>1</Type><GameVersion>1.0</GameVersion>
            </OfferItem>
            <OfferItem UID="DAO_PRC_OCP_1" ExtendedModuleUID="single player" Priority="100" Presentation="1">
                <Price>0</Price><Type>1</Type><GameVersion>1.0</GameVersion>
            </OfferItem>
            <OfferItem UID="DAO_PRC_TYPE0" ExtendedModuleUID="Single Player" Priority="50" Presentation="1">
                <Price>0</Price><Type>0</Type><GameVersion>1.0</GameVersion>
            </OfferItem>
            <OfferItem UID="DAO_PRC_OTHER" ExtendedModuleUID="DAO_PRC_EP_1" Priority="60" Presentation="1">
                <Price>0</Price><Type>1</Type><GameVersion>1.0</GameVersion>
            </OfferItem>
        </OfferList>"#,
    );
    write(&game.join("Addins/dao_prc_cp_1/module/data/a.gda"), b"a");
    write(&game.join("Addins/dao_prc_cp_2/module/data/b.gda"), b"b");
    write(&game.join("Addins/dao_prc_dis/module/data/c.gda"), b"c");
    write(&game.join("Offers/dao_prc_ocp_2/module/dao_prc_ocp_2.cif"), b"cif");

    let index = crate::Index::build(&game, Some(&docs), None).unwrap();
    let records = add_in_records(
        &add_in_items(&game, Some(&docs), "en-us"),
        |_| None,
        |uid| find_add_in_folder(Some(&docs.join("AddIns")), &game.join("Addins"), uid),
        |_| true,
        |_| false,
    );
    assert_eq!(
        index.module_cif_names(&records, "Single Player"),
        ["dao_prc_cp_1", "dao_prc_cp_2", "dao_prc_ocp_1", "dao_prc_ocp_2"]
    );
    assert_eq!(index.module_cif_names(&records, "DAO_PRC_EP_1"), ["dao_prc_other"]);

    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
fn link_file(target: &Path, link: &Path) -> bool {
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(target, link).is_ok()
}

#[cfg(windows)]
fn link_file(target: &Path, link: &Path) -> bool {
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::os::windows::fs::symlink_file(target, link).is_ok()
}

#[cfg(unix)]
fn link_dir(target: &Path, link: &Path) -> bool {
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(target, link).is_ok()
}

#[cfg(windows)]
fn link_dir(target: &Path, link: &Path) -> bool {
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::os::windows::fs::symlink_dir(target, link).is_ok()
}

/// Issue #659: Vortex deploys mods as symlinks. `collect()`, `directory_source_opens()`, and `folders_sorted()`
/// must follow file and directory symlinks, use the target's size/mtime for cache stamps, ignore broken links,
/// and break circular directory symlink loops.
#[test]
fn install_index_follows_symlinks_for_overrides_archives_and_addins() {
    let root = temp_dir("symlinks");
    let game = root.join("game");
    let docs = root.join("docs");
    let staging = root.join("vortex_staging");
    let cache = root.join("cache");

    // Vanilla base file to override.
    write(
        &game.join("packages/core/data/hf_genfl_morrigan.mor"),
        b"vanilla_purple",
    );

    // 1. Symlinked loose override file (Vortex deployment).
    let morph_payload = b"modded_red_lips_payload_longer_than_link";
    let staged_morph = staging.join("morrigan_mod/hf_genfl_morrigan.mor");
    write(&staged_morph, morph_payload);
    if !link_file(
        &staged_morph,
        &docs.join("packages/core/override/test/hf_genfl_morrigan.mor"),
    ) {
        // Unprivileged Windows runners cannot create symlinks without Developer Mode.
        fs::remove_dir_all(root).unwrap();
        return;
    }

    // 2. Symlinked `.erf` archive in override.
    let erf_v1 = make_erf(erf::Version::V20, 0, &[("linked_pack.gda", b"v1")]);
    let staged_erf = staging.join("pack_mod/mod_pack.erf");
    write(&staged_erf, &erf_v1);
    assert!(link_file(
        &staged_erf,
        &docs.join("packages/core/override/mod_pack.erf"),
    ));

    // 3. Symlinked subfolder inside override.
    let staged_sub = staging.join("sub_mod");
    write(&staged_sub.join("from_sub.gda"), b"from_linked_dir");
    assert!(link_dir(&staged_sub, &docs.join("packages/core/override/linked_sub")));

    // 4. Symlinked top-level AddIn folder in Documents/AddIns (`folders_sorted`).
    write(
        &docs.join("Settings/AddIns.xml"),
        br#"<AddInsList>
            <AddInItem UID="mod_linked_addin" ExtendedModuleUID="Single Player" Priority="100" Enabled="1" Format="1">
                <Type>1</Type>
            </AddInItem>
            <AddInItem UID="mod_shadow_addin" ExtendedModuleUID="Single Player" Priority="100" Enabled="1" Format="1">
                <Type>1</Type>
            </AddInItem>
            <AddInItem UID="mod_broken_addin" ExtendedModuleUID="Single Player" Priority="100" Enabled="1" Format="1">
                <Type>1</Type>
            </AddInItem>
        </AddInsList>"#,
    );
    let staged_addin = staging.join("mod_linked_addin");
    write(&staged_addin.join("core/data/addin_item.gda"), b"from_linked_addin");
    assert!(link_dir(&staged_addin, &docs.join("AddIns/mod_linked_addin")));

    // 5. Profile AddIn with symlinked subfolder shadows game AddIn (`directory_source_opens`),
    //    while a broken symlink in profile AddIn does NOT shadow game AddIn.
    write(
        &game.join("Addins/mod_shadow_addin/core/data/game_only.gda"),
        b"game_shadowed",
    );
    let staged_shadow_sub = staging.join("shadow_sub");
    write(&staged_shadow_sub.join("profile_only.gda"), b"profile_wins");
    assert!(link_dir(
        &staged_shadow_sub,
        &docs.join("AddIns/mod_shadow_addin/core/data/nested"),
    ));

    write(
        &game.join("Addins/mod_broken_addin/core/data/still_visible.gda"),
        b"game_kept",
    );
    assert!(link_file(
        &staging.join("does_not_exist.gda"),
        &docs.join("AddIns/mod_broken_addin/core/data/dangling.gda"),
    ));

    // 6. Broken loose override symlink + ancestor directory loop + mutual cycle.
    assert!(link_file(
        &staging.join("missing.mor"),
        &docs.join("packages/core/override/broken.mor"),
    ));
    assert!(link_dir(
        &docs.join("packages/core/override"),
        &docs.join("packages/core/override/self_loop"),
    ));
    let cycle_a = staging.join("cycle_a");
    let cycle_b = staging.join("cycle_b");
    write(&cycle_a.join("cycle_file.gda"), b"once");
    fs::create_dir_all(&cycle_b).unwrap();
    assert!(link_dir(&cycle_b, &cycle_a.join("to_b")));
    assert!(link_dir(&cycle_a, &cycle_b.join("to_a")));
    assert!(link_dir(&cycle_a, &docs.join("packages/core/override/cycle_entry")));

    let index = InstallIndex::build(&game, Some(&docs), Some(&cache), None).unwrap();
    assert_eq!(index.read("hf_genfl_morrigan.mor").unwrap(), morph_payload);
    let morph_copy = index
        .find("hf_genfl_morrigan.mor")
        .unwrap()
        .iter()
        .find(|c| c.archive == LOOSE)
        .unwrap();
    assert_eq!(morph_copy.size, morph_payload.len() as u32);
    assert_eq!(index.read("linked_pack.gda").unwrap(), b"v1");
    assert_eq!(index.read("from_sub.gda").unwrap(), b"from_linked_dir");
    assert_eq!(index.read("addin_item.gda").unwrap(), b"from_linked_addin");
    assert_eq!(index.read("profile_only.gda").unwrap(), b"profile_wins");
    assert!(
        !index.has("game_only.gda"),
        "profile AddIn symlinked subfolder must shadow install AddIn"
    );
    assert_eq!(
        index.read("still_visible.gda").unwrap(),
        b"game_kept",
        "broken symlink in profile AddIn must not shadow install AddIn"
    );
    assert!(!index.has("broken.mor"));
    assert_eq!(index.read("cycle_file.gda").unwrap(), b"once");

    // Replacing the target `.erf` with a different size invalidates the directory cache cleanly.
    let erf_v2 = make_erf(erf::Version::V20, 0, &[("linked_pack.gda", b"v2_updated_payload")]);
    write(&staged_erf, &erf_v2);
    let rebuilt = InstallIndex::build(&game, Some(&docs), Some(&cache), None).unwrap();
    assert_eq!(rebuilt.read("linked_pack.gda").unwrap(), b"v2_updated_payload");

    fs::remove_dir_all(root).unwrap();
}
