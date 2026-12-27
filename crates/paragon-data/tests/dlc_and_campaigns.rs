//! Live-install verification of `DAOrigins.exe` `.rdata` key extraction, ERF V2.2 Blowfish decryption,
//! `__support/userdocs` fallback, and multi-campaign `world_of_module` loading.
//!
//! Skipped cleanly when no Dragon Age: Origins install is available (`PARAGON_GAME` selects the install).
//! Never prints any key bytes, passwords, or digests.

mod common;

use std::path::{Path, PathBuf};

use paragon_assets::Index;
use paragon_data::add_ins;
use paragon_data::install_data::InstallData;
use paragon_data::save::campaign::{module_cif_path, module_file_opens, world_of_module};
use paragon_formats::{erf, gff3, gff4, ncs, tlk};

fn game_dir() -> Option<PathBuf> {
    common::open::<PathBuf>().filter(|game| game.join("bin_ship").join("DAOrigins.exe").is_file())
}

#[test]
fn gog_exe_extracts_49_keys_and_decrypts_encrypted_dlcs() {
    let Some(game) = game_dir() else {
        return;
    };

    let exe = game.join("bin_ship").join("DAOrigins.exe");
    let ring = erf::KeyRing::from_exe(&exe).expect("read DAOrigins.exe");
    assert_eq!(ring.len(), 49, "expected all 49 built-in DLC keys");

    let index = Index::build(&game, None, None).expect("build install index");

    let dlcs = [
        "DAO_PRC_EP_1",
        "DAO_PRC_CP_1",
        "DAO_PRC_CP_2",
        "DAO_PRC_CP_3",
        "DAO_PRC_DRK",
        "DAO_PRC_LEL",
        "DAO_PRC_GIB",
        "DAO_PRC_STR",
    ];
    for uid in dlcs {
        assert!(index.whole(uid), "expected {uid} to be wholly readable");
    }

    // Verify `add_ins::records_with_profile(None, ...)` falls back to `__support/userdocs/AddIns.xml`, or where the
    // install has none to each add-in's `manifest.xml`, and marks every wholly readable DLC as authorized.
    let records = add_ins::records_with_profile(None, &index, &game, |_| None).expect("userdocs add-in records");
    for uid in dlcs {
        let rec = records
            .iter()
            .find(|r| r.uid.eq_ignore_ascii_case(uid))
            .unwrap_or_else(|| panic!("missing add-in record for {uid}"));
        assert!(rec.authorized, "expected {uid} record to be authorized");
    }

    // Verify `load_offers(None, ...)` falls back to `__support/userdocs/offers.xml`. Only an install unpacked from
    // GOG's offline installer holds that folder (`tools/unpack_dao.sh`); a GOG Galaxy install has none, and with no
    // profile either there is no list to read, as for the exe (`OfferManager::LoadOffers` 0x004A3D40 reads the
    // profile's offers.xml alone).
    let bundled = game.join("__support").join("userdocs").join("offers.xml").is_file();
    let offers = add_ins::load_offers(None, &game, "en-us", |_| None, [',', '.'], |name| index.has(name));
    assert_eq!(
        !offers.is_empty(),
        bundled,
        "expected offers exactly where the install has __support/userdocs/offers.xml"
    );

    // Verify every encrypted V2.2 ERF across all `Addins/` has a matching key, and decrypt + parse
    // real `.ncs`, `.gda`/`.uti`/`.are`, and `.dds` entries through both `erf` and `Index::read`.
    let mut encrypted_erfs = 0usize;
    let mut checked_ncs = 0usize;
    let mut checked_gff = 0usize;
    let mut checked_dds = 0usize;
    let mut checked_via_index = 0usize;
    walk_encrypted_erfs(
        &game.join("Addins"),
        &ring,
        &index,
        &mut encrypted_erfs,
        &mut checked_ncs,
        &mut checked_gff,
        &mut checked_dds,
        &mut checked_via_index,
    );
    assert!(encrypted_erfs > 0, "expected encrypted V2.2 ERFs in Addins/");
    assert!(checked_ncs > 0, "expected decrypted .ncs files from encrypted DLCs");
    assert!(
        checked_gff > 0,
        "expected decrypted .gda/.uti/.are files from encrypted DLCs"
    );
    assert!(checked_dds > 0, "expected decrypted .dds files from encrypted DLCs");
    assert!(
        checked_via_index > 0,
        "expected encrypted DLC files read via Index::read"
    );

    // Verify DLC talk tables load cleanly through the index.
    let tlk_bytes = index
        .read("dao_prc_cp_1_en-us.tlk")
        .expect("read DLC talk table dao_prc_cp_1_en-us.tlk");
    assert!(tlk_bytes.starts_with(b"GFF "));
    assert!(tlk::Table::parse(tlk_bytes.as_slice()).is_ok());
}

fn walk_encrypted_erfs(
    dir: &Path,
    ring: &erf::KeyRing,
    index: &Index,
    encrypted_erfs: &mut usize,
    checked_ncs: &mut usize,
    checked_gff: &mut usize,
    checked_dds: &mut usize,
    checked_via_index: &mut usize,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk_encrypted_erfs(
                &path,
                ring,
                index,
                encrypted_erfs,
                checked_ncs,
                checked_gff,
                checked_dds,
                checked_via_index,
            );
            continue;
        }
        let is_erf = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("erf") || e.eq_ignore_ascii_case("rim"));
        if !is_erf {
            continue;
        }
        let Ok(file) = std::fs::File::open(&path) else {
            continue;
        };
        let mut head = [0u8; erf::HEADER_SIZE_V22];
        if read_exact_pos(&file, 0, &mut head).is_err() {
            continue;
        }
        let Ok(header) = erf::read_header(&head) else {
            continue;
        };
        if !header.is_blowfish_dao() {
            continue;
        }
        *encrypted_erfs += 1;
        assert!(
            ring.cipher_for(&header).is_some(),
            "missing key for encrypted ERF {}",
            path.display()
        );
        if *checked_ncs >= 8 && *checked_gff >= 8 && *checked_dds >= 4 && *checked_via_index >= 8 {
            continue;
        }
        let dir_size = header.directory_size().expect("directory size");
        let mut dir_buf = vec![0u8; dir_size];
        read_exact_pos(&file, 0, &mut dir_buf).expect("read directory");
        let erf_dir = erf::Directory::read(&dir_buf).expect("parse directory");

        for item in &erf_dir.entries {
            let lower = item.name.to_ascii_lowercase();
            let want_ncs = lower.ends_with(".ncs") && *checked_ncs < 8;
            let want_dds = lower.ends_with(".dds") && *checked_dds < 4;
            let want_gff =
                (lower.ends_with(".gda") || lower.ends_with(".uti") || lower.ends_with(".are")) && *checked_gff < 8;
            if !(want_ncs || want_dds || want_gff) {
                continue;
            }
            let range = item.packed_range();
            let mut buf = vec![0u8; (range.end - range.start) as usize];
            read_exact_pos(&file, range.start, &mut buf).expect("read packed entry");
            erf::decrypt_entry_in_place(&erf_dir.header, item, &mut buf, Some(ring)).expect("decrypt entry");
            if want_ncs {
                assert!(buf.starts_with(b"NCS "), "invalid NCS magic in {}", item.name);
                assert!(ncs::read(&buf).is_some(), "failed to parse decrypted NCS {}", item.name);
                *checked_ncs += 1;
            } else if want_dds {
                assert!(buf.starts_with(b"DDS "), "invalid DDS magic in {}", item.name);
                *checked_dds += 1;
            } else if want_gff {
                let valid_gff4 = buf.starts_with(b"GFF ") && gff4::File::parse(&buf).is_ok();
                let valid_gff3 = buf.len() >= 8 && &buf[4..8] == b"V3.2" && gff3::File::parse(&buf).is_ok();
                assert!(valid_gff4 || valid_gff3, "invalid GFF magic in {}", item.name);
                *checked_gff += 1;
            }
            if *checked_via_index < 8
                && let Ok(via_index) = index.read(&item.name)
            {
                assert_eq!(via_index, buf, "Index::read mismatch for {}", item.name);
                *checked_via_index += 1;
            }
        }
    }
}

#[cfg(unix)]
fn read_exact_pos(file: &std::fs::File, mut offset: u64, mut buf: &mut [u8]) -> std::io::Result<()> {
    use std::os::unix::fs::FileExt;
    while !buf.is_empty() {
        let n = file.read_at(buf, offset)?;
        if n == 0 {
            return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "eof"));
        }
        offset += n as u64;
        buf = &mut buf[n..];
    }
    Ok(())
}

#[cfg(windows)]
fn read_exact_pos(file: &std::fs::File, mut offset: u64, mut buf: &mut [u8]) -> std::io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !buf.is_empty() {
        let n = file.seek_read(buf, offset)?;
        if n == 0 {
            return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "eof"));
        }
        offset += n as u64;
        buf = &mut buf[n..];
    }
    Ok(())
}

#[test]
fn ostagar_extends_the_single_player_module_only_when_enabled() {
    let Some(game) = game_dir() else {
        return;
    };
    let index = Index::build(&game, None, None).expect("build install index");
    let records = add_ins::records(&index, &game, |_| None).expect("add-in records");
    let enabled = records
        .iter()
        .any(|r| r.uid.eq_ignore_ascii_case("dao_prc_cp_1") && r.enabled);
    let profile = std::env::temp_dir().join(format!("paragon-extensions-{}.dap", std::process::id()));
    let data = InstallData::new(&index, None);
    let world = world_of_module(&game, &index, &profile, "single player", &data, |_| {});
    let scripts = &world.module_lists().add_in_scripts;
    assert_eq!(
        scripts.iter().filter(|s| s.eq_ignore_ascii_case("module_kcc")).count(),
        usize::from(enabled)
    );
    assert!(!scripts.iter().any(|s| s.eq_ignore_ascii_case("gxa_module")));
}

#[test]
fn awakening_and_leliana_campaigns_mount_packages_and_build_worlds() {
    let Some(game) = game_dir() else {
        return;
    };

    let own_profile = std::env::temp_dir().join(format!("paragon-campaign-verify-{}.dap", std::process::id()));

    for campaign in ["DAO_PRC_EP_1", "DAO_PRC_LEL"] {
        assert!(module_cif_path(&game, None, campaign).is_some(), "{campaign}");
        assert!(module_file_opens(&game, campaign), "{campaign}");
        let index = Index::build_for_campaign(&game, None, None, campaign).expect("build campaign index");
        if campaign == "DAO_PRC_EP_1" {
            assert!(
                index.packages().iter().any(|p| p == "core_ep1"),
                "expected packages/core_ep1 mounted for Awakening, got {:?}",
                index.packages()
            );
        }
        let data = InstallData::new(&index, None);
        let world = world_of_module(&game, &index, &own_profile, campaign, &data, |_| {});
        assert_eq!(world.module_lists().module_name, campaign);
        let expected_hero_tag = if campaign == "DAO_PRC_LEL" {
            "player_leliana"
        } else {
            "player"
        };
        assert_eq!(
            world.get(world.hero()).map(|o| o.tag.as_str()),
            Some(expected_hero_tag),
            "expected {campaign} hero to inherit default_player.utc's Tag"
        );
        assert_eq!(
            world.by_tag(expected_hero_tag, 0),
            Some(world.hero()),
            "expected {campaign} hero to be indexed under {expected_hero_tag}"
        );
        let script = world.script_state(world.module()).map_or_default(|s| s.script.as_str());
        assert!(!script.is_empty(), "expected {campaign} module script");
        assert!(
            !world.module_lists().list_order.0.is_empty(),
            "expected {campaign} area lists"
        );
    }
}

#[test]
fn honnleath_puzzle_uses_the_addin_placeable_types() {
    use paragon_data::save::area::{placeable_appearance, placeable_model};
    use paragon_data::tables::Tables;

    let Some(game) = game_dir() else { return };
    let index = Index::build(&game, None, None).expect("install index");
    if !index.has("shl200ip_puzzle_tile.utp") {
        return;
    }
    assert_eq!(
        placeable_model(&index, "shl200ip_puzzle_tile").as_deref(),
        Some("plc_SHLpuzzle_0")
    );
    for template in [
        "shl200ip_puzzle_tile",
        "shl200ip_puzzle_start",
        "shl200ip_puzzle_end",
        "shl200ip_crystal_01",
        "shl200ip_barrier_blocker",
    ] {
        let appearance = placeable_appearance(&index, template).expect("placeable appearance");
        // Read the unmerged Stone Prisoner table (dao_prc_cp_2/core/data/2da.erf) directly.
        // GetPlaceableBaseType (0x0065EFC0) returns the byte on the object.
        let row = index
            .file_row("placeable_types_shl.gda", appearance)
            .expect("Stone Prisoner row");
        let base = row
            .get("BaseType")
            .and_then(paragon_data::tables::Cell::number)
            .expect("base type");
        let model = row.get("ModelName").and_then(|cell| cell.text()).expect("model name");
        assert_eq!(
            paragon_data::placeable_types::base_type(&index, appearance).map(f64::from),
            Some(base),
            "{template} appearance {appearance}"
        );
        assert_eq!(
            placeable_model(&index, template).as_deref(),
            Some(model),
            "{template} appearance {appearance}"
        );
    }
}
