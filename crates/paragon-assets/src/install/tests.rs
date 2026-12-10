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
    write(&game.join("packages/core/data/base.rim"), &core_rim);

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
    let long = format!("λ{}.gda", "X".repeat(160));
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
            ["a.gda", "pick.gda", "z.gda", &lower]
        );
        assert_eq!(index.read("pIcK.GDa").unwrap(), b"first entry");
        assert_eq!(index.read(&long).unwrap(), b"loose");
        assert_eq!(index.file(&long), Some(loose.clone()));
        assert!(!index.has(&long.to_uppercase()), "only ASCII case is folded");
        assert_eq!(index.listed(".GdA"), [&lower, "pick.gda", "z.gda", "a.gda"]);
        assert_eq!(index.prefixed("λX"), [lower.as_str()]);
        assert!(index.prefixed("x").is_empty());
    }

    let _ = fs::remove_dir_all(root);
}

#[test]
fn encrypted_erf_and_plain_copies_and_addins() {
    let root = temp_dir("addins");
    let game = root.join("game");
    let docs = root.join("docs");
    let copies = root.join("copies");

    let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<AddInsList>
  <AddInItem UID="DAO_PRC_CP_1" Name="PRC_CP1_Cailan" ExtendedModuleUID="Single Player" Priority="200" Enabled="1" State="2" BioWare="1">
<Title DefaultText="The King's Armor">
  <en-us><![CDATA[The King's Armor]]></en-us>
  <fr-fr><![CDATA[L'armure du roi]]></fr-fr>
</Title>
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
    assert_eq!(idx1.addins()[0].name, "PRC_CP1_Cailan");
    assert_eq!(idx1.addins()[0].title_in("fr-FR"), "L'armure du roi");
    assert_eq!(idx1.addins()[0].title_in("ja-jp"), "The King's Armor");
    assert_eq!(idx1.addins()[0].title_in("de-de"), "");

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
    let index = InstallIndex::build(&game, None, None, None).unwrap();

    // Missing resource -> NotFound
    let missing = index.read("does_not_exist.gda").unwrap_err();
    assert!(!missing.is_read_error());

    // Truncated file that still exists -> ReadError
    fs::write(&loose, b"short").unwrap();
    let err = index.read("shrink.dat").unwrap_err();
    assert!(err.is_read_error());
    assert!(err.to_string().starts_with("read error: "));

    // Deleted file -> NotFound (vanished since index)
    fs::remove_file(&loose).unwrap();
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
    let index = InstallIndex::build(&game, None, None, None).unwrap();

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
    assert_eq!(setup_language_code("CZ"), "cs-cz");
    assert_eq!(setup_language_code("xx"), "");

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
