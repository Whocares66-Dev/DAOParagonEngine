//! The add-in manager's records from the player's settings, loaded by paragon-assets' `add_in_records` (the one load
//! the install index mounts from) with the release date written in the locale (`Online::ParseReleaseDate` 0x004AA890,
//! called by `ParseAddInItem` 0x005F65C0), the entitlements and the images the running install answers.

mod offers;

pub use offers::load_offers;

use std::path::{Path, PathBuf};

use paragon_formats::addins::AddInRecord;

/// The settings' file the add-in manager reads (`OPTIONS` alias + L"AddIns.xml", 0x005FA760).
const ADD_INS_XML: &str = "AddIns.xml";
/// The profile's settings folder (the `OPTIONS` alias, `userDir + L"Settings\\"`).
const SETTINGS_FOLDER: &str = "Settings";
/// The add-ins' folder under the profile and under the install (`ADDINS` and `BUILD_ADDINS`: L"AddIns\\").
pub(crate) const ADD_INS_FOLDER: &str = "AddIns";

/// The characters `ToAddInRecord` (0x005F3AB0) trims from both ends of a text (`Trim(L"\t\n ")`).
const TRIM: [char; 3] = ['\t', '\n', ' '];

fn trimmed(s: &str) -> String {
    s.trim_matches(TRIM).to_owned()
}

/// Find a directory matching `name` case-insensitively inside `parent` (GOG ships `Addins/`, Windows creates `AddIns/`).
pub(crate) fn find_dir_ci(parent: &Path, name: &str) -> Option<PathBuf> {
    find_child_ci(parent, name, Path::is_dir)
}

/// Find a regular file matching `name` case-insensitively inside `parent`.
pub(crate) fn find_file_ci(parent: &Path, name: &str) -> Option<PathBuf> {
    find_child_ci(parent, name, Path::is_file)
}

fn find_child_ci(parent: &Path, name: &str, accept: fn(&Path) -> bool) -> Option<PathBuf> {
    let direct = parent.join(name);
    if accept(&direct) {
        return Some(direct);
    }
    std::fs::read_dir(parent)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| {
            accept(p)
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case(name))
        })
}

/// Find `<game>/__support/userdocs/<file_name>` case-insensitively (GOG Ultimate Edition default userdocs).
pub(crate) fn find_userdocs_file(game: &Path, file_name: &str) -> Option<std::path::PathBuf> {
    let support = find_dir_ci(game, "__support")?;
    let userdocs = find_dir_ci(&support, "userdocs")?;
    find_file_ci(&userdocs, file_name)
}

fn sorted_dirs(root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut dirs: Vec<_> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    dirs
}

/// Cache the same records the journal reads for the lifetime of this campaign's index.
/// The commands need no localized dates or prices.
pub(crate) fn prc(install: &paragon_assets::Index) -> std::sync::Arc<paragon_core::app::add_ins::Prc> {
    install.kept(|| {
        let (game, profile, campaign) = install.add_in_context();
        let records = records_with_profile(profile, install, game, |_| None).unwrap_or_default();
        let offers = load_offers(
            profile,
            game,
            &paragon_assets::language(),
            |_| None,
            [',', '.'],
            |name| install.has(name),
        );
        paragon_core::app::add_ins::Prc::for_campaign(records, !offers.is_empty(), campaign)
    })
}

/// Part of `AddInsManager::WriteToSave` (0x005F03D0): enabled, authorized add-ins of `install` and their ten localized
/// titles for a save's `SavegameAddinsList` (field 16006).
pub fn saved_add_ins(install: &paragon_assets::Index) -> Vec<paragon_formats::save::SavedAddIn> {
    paragon_core::save::worker::write_add_ins_to_save(&prc(install).add_ins)
}

/// The add-in manager's records as `LoadAddIns` (0x005FA760) loads them at the start: paragon-assets'
/// `add_in_records` of the items `add_in_items` finds (the profile's AddIns.xml, else Paragon's fallbacks), the same
/// load the install index mounts from. Each item's folder is looked for under the profile's `AddIns\` and the
/// install's (`EclipseGame` 0x0040F000's `ADDINS` and `BUILD_ADDINS`), authorized where the install reads the add-in
/// whole (`install.whole(uid)`), enabled or not: `AddParsedEntry` (0x005FA590) authorizes a record apart from its
/// `enabled`, so one the player turns back on in the content manager is authorized already. Its release date is made
/// by `release_date`. None where no item is found.
pub fn records(
    install: &paragon_assets::Index,
    game: &Path,
    release_date: impl Fn(&str) -> Option<String>,
) -> Option<Vec<AddInRecord>> {
    let profile = paragon_assets::profile_folder();
    records_with_profile(profile.as_deref(), install, game, release_date)
}

/// Like [`records`], with an explicit Documents profile directory (or `None` when none exists).
pub fn records_with_profile(
    profile: Option<&Path>,
    install: &paragon_assets::Index,
    game: &Path,
    release_date: impl Fn(&str) -> Option<String>,
) -> Option<Vec<AddInRecord>> {
    records_of_settings(
        profile,
        game,
        release_date,
        |uid| install.whole(uid),
        |name| install.has(name),
    )
}

/// The records of the settings as they are on disk now: the items `add_in_items` finds, each one's folder looked for
/// under the profile's `AddIns\` and the install's, made records by paragon-assets' `add_in_records` with the
/// caller's answers for what is authorized and which images are resources. The content manager writes an add-in's
/// enabling to the profile's AddIns.xml at once, so this read is the manager's list as the player last left it,
/// where an install index keeps the list of when it was built. None where no item is found.
pub(crate) fn records_of_settings(
    profile: Option<&Path>,
    game: &Path,
    release_date: impl Fn(&str) -> Option<String>,
    authorized: impl Fn(&str) -> bool,
    has_resource: impl Fn(&str) -> bool,
) -> Option<Vec<AddInRecord>> {
    let items = paragon_assets::add_in_items(game, profile, &paragon_assets::language());
    if items.is_empty() {
        return None;
    }
    let profile_add_ins = profile.and_then(|p| find_dir_ci(p, ADD_INS_FOLDER));
    let install_add_ins = find_dir_ci(game, ADD_INS_FOLDER).unwrap_or_else(|| game.join(ADD_INS_FOLDER));
    Some(paragon_assets::add_in_records(
        &items,
        release_date,
        |uid| paragon_assets::find_add_in_folder(profile_add_ins.as_deref(), &install_add_ins, uid),
        authorized,
        has_resource,
    ))
}

/// Decodes raw `AddIns.xml` bytes (UTF-8 with optional BOM, or UTF-16LE/BE) into a `String`
/// alongside whether a UTF-8 BOM was present.
fn decode_xml_text(bytes: &[u8]) -> Result<(String, bool), String> {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        let text = String::from_utf8(rest.to_vec()).map_err(|e| format!("invalid UTF-8 in AddIns.xml: {e}"))?;
        return Ok((text, true));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(u16::from_le_bytes)
            .collect();
        return Ok((String::from_utf16_lossy(&units), false));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(u16::from_be_bytes)
            .collect();
        return Ok((String::from_utf16_lossy(&units), false));
    }
    let text = String::from_utf8(bytes.to_vec()).map_err(|e| format!("invalid UTF-8 in AddIns.xml: {e}"))?;
    Ok((text, false))
}

/// Parses the next XML attribute `(name, value_range_inside_quotes)` starting at `pos` inside an opening tag slice.
fn next_xml_attr(tag: &str, mut pos: usize) -> Option<(&str, std::ops::Range<usize>, usize)> {
    let bytes = tag.as_bytes();
    let len = bytes.len();
    while pos < len && bytes[pos].is_ascii_whitespace() {
        pos += 1;
    }
    if pos >= len || bytes[pos] == b'>' || bytes[pos] == b'/' {
        return None;
    }
    let name_start = pos;
    while pos < len && !bytes[pos].is_ascii_whitespace() && bytes[pos] != b'=' && bytes[pos] != b'>' {
        pos += 1;
    }
    let name = &tag[name_start..pos];
    while pos < len && bytes[pos].is_ascii_whitespace() {
        pos += 1;
    }
    if pos >= len || bytes[pos] != b'=' {
        return None;
    }
    pos += 1;
    while pos < len && bytes[pos].is_ascii_whitespace() {
        pos += 1;
    }
    if pos >= len || (bytes[pos] != b'"' && bytes[pos] != b'\'') {
        return None;
    }
    let quote = bytes[pos];
    pos += 1;
    let val_start = pos;
    while pos < len && bytes[pos] != quote {
        pos += 1;
    }
    if pos >= len {
        return None;
    }
    let val_end = pos;
    pos += 1;
    Some((name, val_start..val_end, pos))
}

/// Updates `Enabled="0|1"` on the `<AddInItem ...>` opening tag whose `UID` attribute matches `uid`
/// (trimmed, ASCII case-insensitive). Returns `Some(updated_xml)` when a matching item was found.
pub fn update_add_ins_xml_enabled(xml: &str, uid: &str, enabled: bool) -> Option<String> {
    let target_uid = uid.trim();
    let value = if enabled { "1" } else { "0" };
    let bytes = xml.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let Some(rel) = xml[i..].find('<') else {
            break;
        };
        i += rel;
        if xml[i..].starts_with("<![CDATA[") {
            let end = xml[i + 9..].find("]]>").map_or(bytes.len(), |off| i + 9 + off + 3);
            i = end;
            continue;
        }
        if xml[i..].starts_with("<!--") {
            let end = xml[i + 4..].find("-->").map_or(bytes.len(), |off| i + 4 + off + 3);
            i = end;
            continue;
        }
        if xml[i..].starts_with("<AddInItem")
            && bytes
                .get(i + 10)
                .is_some_and(|b| b.is_ascii_whitespace() || *b == b'>' || *b == b'/')
        {
            // Scan to the end of the opening tag, respecting quoted attribute values.
            let mut j = i + 10;
            let mut quote: Option<u8> = None;
            while j < bytes.len() {
                let b = bytes[j];
                if let Some(q) = quote {
                    if b == q {
                        quote = None;
                    }
                } else if b == b'"' || b == b'\'' {
                    quote = Some(b);
                } else if b == b'>' {
                    break;
                }
                j += 1;
            }
            if j >= bytes.len() {
                break;
            }
            let tag = &xml[i..=j];
            let mut pos = 10usize;
            let mut uid_matches = false;
            let mut enabled_range: Option<std::ops::Range<usize>> = None;
            while let Some((attr_name, val_range, next_pos)) = next_xml_attr(tag, pos) {
                if attr_name == "UID" && tag[val_range.clone()].trim().eq_ignore_ascii_case(target_uid) {
                    uid_matches = true;
                } else if attr_name == "Enabled" {
                    enabled_range = Some(val_range);
                }
                pos = next_pos;
            }
            if uid_matches {
                let mut out = String::with_capacity(xml.len() + 16);
                if let Some(range) = enabled_range {
                    out.push_str(&xml[..i + range.start]);
                    out.push_str(value);
                    out.push_str(&xml[i + range.end..]);
                } else {
                    let insert_at = if tag.ends_with("/>") { j - 1 } else { j };
                    out.push_str(&xml[..insert_at]);
                    out.push_str(" Enabled=\"");
                    out.push_str(value);
                    out.push('"');
                    out.push_str(&xml[insert_at..]);
                }
                return Some(out);
            }
            i = j + 1;
            continue;
        }
        i += 1;
    }
    None
}

fn xml_escape_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Persists an add-in's enabled state to `<profile>/Settings/AddIns.xml`.
///
/// If `<profile>/Settings/AddIns.xml` does not exist yet, seeds it from `<game>/__support/userdocs/AddIns.xml`
/// when present, or builds a minimal `<AddInsList>` from installed manifests.
pub fn set_add_in_enabled_in_profile(profile: &Path, game: &Path, uid: &str, enabled: bool) -> Result<(), String> {
    let settings_dir = find_dir_ci(profile, SETTINGS_FOLDER).unwrap_or_else(|| profile.join(SETTINGS_FOLDER));
    std::fs::create_dir_all(&settings_dir)
        .map_err(|e| format!("create settings directory {}: {e}", settings_dir.display()))?;
    let target_path = find_file_ci(&settings_dir, ADD_INS_XML).unwrap_or_else(|| settings_dir.join(ADD_INS_XML));

    let (mut xml, had_bom) = if target_path.is_file() {
        let bytes = std::fs::read(&target_path).map_err(|e| format!("read {}: {e}", target_path.display()))?;
        decode_xml_text(&bytes)?
    } else if let Some(userdocs) = find_userdocs_file(game, ADD_INS_XML) {
        let bytes = std::fs::read(&userdocs).map_err(|e| format!("read {}: {e}", userdocs.display()))?;
        decode_xml_text(&bytes)?
    } else {
        // Neither list: the installed add-ins' manifests (paragon-assets' `add_in_items`, Paragon's fallback).
        let items = paragon_assets::add_in_items(game, Some(profile), &paragon_assets::language());
        let mut generated = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<AddInsList>\n");
        for item in &items {
            let item_enabled = if item.uid.trim().eq_ignore_ascii_case(uid.trim()) {
                enabled
            } else {
                item.enabled
            };
            generated.push_str(&format!(
                "  <AddInItem UID=\"{}\" ExtendedModuleUID=\"{}\" Priority=\"{}\" Enabled=\"{}\" Format=\"1\" BioWare=\"{}\" RequiresAuthorization=\"{}\"><Title DefaultText=\"{}\"/><Type>{}</Type></AddInItem>\n",
                xml_escape_attr(item.uid.trim()),
                xml_escape_attr(item.module.trim()),
                item.priority,
                u8::from(item_enabled),
                u8::from(item.bioware),
                u8::from(item.requires_authorization),
                xml_escape_attr(item.title.trim()),
                xml_escape_attr(item.kind.trim()),
            ));
        }
        generated.push_str("</AddInsList>\n");
        (generated, false)
    };

    if let Some(updated) = update_add_ins_xml_enabled(&xml, uid, enabled) {
        xml = updated;
    } else {
        let snippet = format!(
            "  <AddInItem UID=\"{}\" Priority=\"100\" Enabled=\"{}\" Format=\"1\"><Title DefaultText=\"{}\"/><Type>1</Type></AddInItem>\n",
            xml_escape_attr(uid.trim()),
            u8::from(enabled),
            xml_escape_attr(uid.trim()),
        );
        if let Some(pos) = xml.rfind("</AddInsList>") {
            xml.insert_str(pos, &snippet);
        } else {
            xml.push_str(&snippet);
        }
    }

    let mut out = Vec::with_capacity(xml.len() + 3);
    if had_bom {
        out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    }
    out.extend_from_slice(xml.as_bytes());
    std::fs::write(&target_path, out).map_err(|e| format!("write {}: {e}", target_path.display()))
}

/// GFF4 title and description field IDs in campaign `.cif` files (`CClientExoApp::LoadModuleInfoFromCif` 0x005D7840).
fn cif_locale_field_ids(locale: &str) -> Option<(u32, u32)> {
    match locale.to_ascii_uppercase().as_str() {
        "EN-US" => Some((0x42D2, 0x42DB)),
        "FR-FR" => Some((0x42D3, 0x42DC)),
        "DE-DE" => Some((0x42D4, 0x42DD)),
        "PL-PL" => Some((0x42D5, 0x42DE)),
        "RU-RU" => Some((0x42D6, 0x42DF)),
        "IT-IT" => Some((0x42D7, 0x42E0)),
        "ES-ES" => Some((0x42D8, 0x42E1)),
        "HU-HU" => Some((0x42D9, 0x42E2)),
        "CS-CZ" => Some((0x42DA, 0x42E3)),
        _ => None,
    }
}

/// Reads localized `(display_name, description)` from a module folder's `<stripped>.cif` or `campaign.cif`
/// matching `CClientExoApp::LoadModuleInfoFromCif` (`0x005D7840`).
fn load_module_info_from_cif(dir: &Path, name: &str, locale: &str) -> Option<paragon_core::gui::tree::ModuleInfo> {
    let stripped: String = name.chars().filter(|&c| c != ' ').collect();
    let named_cif = format!("{stripped}.cif");
    let cif_path = find_file_ci(dir, &named_cif).or_else(|| find_file_ci(dir, "campaign.cif"))?;
    let bytes = std::fs::read(&cif_path).ok()?;
    let file = paragon_formats::gff4::File::parse(&bytes).ok()?;
    let root = file.root()?;
    let (display, description) = if let Some((title_id, desc_id)) = cif_locale_field_ids(locale) {
        (
            root.string(title_id).unwrap_or_default(),
            root.string(desc_id).unwrap_or_default(),
        )
    } else {
        (String::new(), String::new())
    };
    let display_name = if display.is_empty() { name.to_owned() } else { display };
    Some(paragon_core::gui::tree::ModuleInfo {
        name: name.to_owned(),
        display_name,
        description,
    })
}

/// Scans non-`"single player"` module folders under `<game>/modules/` and `<profile>/modules/` (deduplicating
/// case-insensitively, game folder first then profile folder), matching the folder-scan half of
/// `CClientExoApp::RefreshModuleInfoList` (`0x005DCD00`).
pub fn scan_module_folder_infos(
    game: &Path,
    profile: Option<&Path>,
    locale: &str,
) -> Vec<paragon_core::gui::tree::ModuleInfo> {
    let mut modules: Vec<paragon_core::gui::tree::ModuleInfo> = Vec::new();
    for root in std::iter::once(game).chain(profile) {
        let Some(modules_dir) = find_dir_ci(root, "modules") else {
            continue;
        };
        for dir in sorted_dirs(&modules_dir) {
            let Some(name) = dir.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.eq_ignore_ascii_case("single player") {
                continue;
            }
            if modules.iter().any(|m| m.name.eq_ignore_ascii_case(name)) {
                continue;
            }
            if let Some(info) = load_module_info_from_cif(&dir, name, locale) {
                modules.push(info);
            }
        }
    }
    modules
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_assets::AddInFolder;

    #[test]
    fn manifest_scans_skip_wrong_types_and_keep_the_first_uid_in_directory_order() {
        let game = std::env::temp_dir().join(format!("paragon-manifests-{}", std::process::id()));
        let root = game.join("Addins");
        for (dir, uid) in [("z", "test"), ("a", "TEST")] {
            let folder = root.join(dir);
            std::fs::create_dir_all(&folder).unwrap();
            let xml = format!(r#"<Manifest><AddInsList><AddInItem UID="{uid}"/></AddInsList></Manifest>"#);
            std::fs::write(folder.join("Manifest.xml"), xml).unwrap();
            assert!(find_dir_ci(&folder, "manifest.xml").is_none());
        }
        assert!(find_file_ci(&root, "A").is_none());
        let items = paragon_assets::add_in_items(&game, None, "en-us");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].uid, "TEST");
        std::fs::remove_dir_all(game).unwrap();
    }

    /// Fixture: an AddIns.xml of three items of format 1: two complete and one with no type (incomplete).
    const FIXTURE: &str = r#"<AddInsList>
<AddInItem UID=" b " Name="B" ExtendedModuleUID="Single Player" Priority="200" Enabled="1" Format="1" RequiresAuthorization="1">
<Title DefaultText="  Bee  "/><Image></Image><ReleaseDate>03/11/2009</ReleaseDate><GameVersion>1.0</GameVersion><Publisher DefaultText=" P "/><Type>1</Type>
</AddInItem>
<AddInItem UID="a" Priority="100" Enabled="1" Format="1"><Title DefaultText="A"/><Image>a_img</Image><Type>2</Type></AddInItem>
<AddInItem UID="c" Priority="50" Enabled="1" Format="1"><Title DefaultText="C"/></AddInItem>
</AddInsList>"#;

    /// `ToAddInRecord` (0x005F3AB0) trims the UID and the title but not the publisher, names an empty image
    /// "DefaultAddIn", and takes the release date as `ParseReleaseDate` gave it; `LoadAddIns` (0x005FA760) keeps the
    /// complete entries whose folders are found, by priority.
    #[test]
    fn to_add_in_record_0x005f3ab0_and_the_load_make_the_managers_records() {
        let records = paragon_assets::add_in_records(
            &paragon_formats::addins::read(FIXTURE.as_bytes(), "en-us").unwrap(),
            |date| (date == "03/11/2009").then(|| "3/11/2009".to_owned()),
            |_| AddInFolder::HasFiles,
            |_| false,
            |name| name == "a_img.dds",
        );
        let uids: Vec<&str> = records.iter().map(|r| r.uid.as_str()).collect();
        assert_eq!(uids, ["a", "b"], "c has no type: incomplete");
        let b = &records[1];
        assert_eq!((b.title.as_str(), b.publisher.as_str()), ("Bee", " P "));
        assert_eq!(
            (b.image.as_str(), b.release_date.as_str()),
            ("DefaultAddIn", "3/11/2009")
        );
        assert_eq!((b.kind, b.enabled, b.requires_authorization), (1, true, true));
        assert_eq!(records[0].image, "a_img");
    }

    #[test]
    fn records_falls_back_to_userdocs_and_sets_authorized_when_whole() {
        let root = std::env::temp_dir().join(format!("paragon-addins-fallback-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let game = root.join("game");
        let profile = root.join("profile");

        let addin_dir = game.join("Addins/dao_test_x/module/data");
        std::fs::create_dir_all(&addin_dir).unwrap();
        std::fs::write(addin_dir.join("test.gda"), b"gda").unwrap();

        let userdocs = game.join("__support/userdocs");
        std::fs::create_dir_all(&userdocs).unwrap();
        std::fs::write(
            userdocs.join("AddIns.xml"),
            r#"<AddInsList>
<AddInItem UID="DAO_TEST_X" Name="UserdocsX" ExtendedModuleUID="Single Player" Priority="100" Enabled="1" Format="1" RequiresAuthorization="1">
  <Title DefaultText="From Userdocs"/><Type>2</Type>
</AddInItem>
</AddInsList>"#,
        )
        .unwrap();

        let install = paragon_assets::Index::build(&game, None, None).unwrap();
        assert!(install.whole("DAO_TEST_X"));

        // Profile lacks Settings/AddIns.xml -> falls back to __support/userdocs/AddIns.xml.
        let recs = records_with_profile(Some(&profile), &install, &game, |_| None).unwrap();
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].uid, "DAO_TEST_X");
        assert_eq!(recs[0].title, "From Userdocs");
        assert!(recs[0].authorized);

        // Profile Settings/AddIns.xml takes precedence over __support/userdocs/AddIns.xml.
        std::fs::create_dir_all(profile.join("Settings")).unwrap();
        std::fs::write(
            profile.join("Settings/AddIns.xml"),
            r#"<AddInsList>
<AddInItem UID="DAO_TEST_X" Name="ProfileX" ExtendedModuleUID="Single Player" Priority="100" Enabled="1" Format="1" RequiresAuthorization="1">
  <Title DefaultText="From Profile"/><Type>2</Type>
</AddInItem>
</AddInsList>"#,
        )
        .unwrap();
        let recs = records_with_profile(Some(&profile), &install, &game, |_| None).unwrap();
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].title, "From Profile");
        assert!(recs[0].authorized);

        let _ = std::fs::remove_dir_all(&root);
    }

    /// An add-in AddIns.xml has disabled, its files installed and readable, shall be a record that is disabled and
    /// authorized: `AddParsedEntry` (0x005FA590) sets `authorized` whatever `enabled` is, so the content manager's
    /// enabling of it needs no second authorization.
    #[test]
    fn add_parsed_entry_0x005fa590_authorizes_a_disabled_add_in() {
        let root = std::env::temp_dir().join(format!("paragon-addins-disabled-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let game = root.join("game");
        let profile = root.join("profile");
        let addin_dir = game.join("Addins/dao_test_y/module/data");
        std::fs::create_dir_all(&addin_dir).unwrap();
        std::fs::write(addin_dir.join("test.gda"), b"gda").unwrap();
        std::fs::create_dir_all(profile.join("Settings")).unwrap();
        std::fs::write(
            profile.join("Settings/AddIns.xml"),
            r#"<AddInsList>
<AddInItem UID="DAO_TEST_Y" Name="Y" ExtendedModuleUID="" Priority="100" Enabled="0" Format="1" RequiresAuthorization="1">
  <Title DefaultText="Disabled"/><Type>2</Type>
</AddInItem>
</AddInsList>"#,
        )
        .unwrap();

        let install = paragon_assets::Index::build(&game, Some(&profile), None).unwrap();
        let recs = records_with_profile(Some(&profile), &install, &game, |_| None).unwrap();
        assert_eq!(recs.len(), 1);
        assert!(!recs[0].enabled);
        assert!(recs[0].requires_authorization && recs[0].authorized);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn update_add_ins_xml_enabled_handles_multibyte_utf8() {
        let xml = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
            <AddInsList>\n\
            <!-- Rückkehr – Kommentar -->\n\
            <AddInItem UID=\"DAO_PRC_CP_1\" Name=\"Rückkehr\" Enabled=\"0\" Format=\"1\">\n\
              <Title DefaultText=\"Rückkehr nach Ostagar\">\n\
                <en-us><![CDATA[Return to Ostagar]]></en-us>\n\
                <de-de><![CDATA[Rückkehr nach Ostagar – Erweiterung]]></de-de>\n\
                <ru-ru><![CDATA[Возвращение в Остагар]]></ru-ru>\n\
              </Title>\n\
              <Type>1</Type>\n\
            </AddInItem>\n\
            <AddInItem UID=\"DAO_TEST\" Name=\"Übung\" Enabled=\"0\" Format=\"1\">\n\
              <Title DefaultText=\"Test\"/><Type>1</Type>\n\
            </AddInItem>\n\
            <AddInItem UID=\"DAO_NO_ATTR\" Format=\"1\"/>\n\
            </AddInsList>";

        let out = update_add_ins_xml_enabled(xml, "DAO_TEST", true).expect("target item found");
        assert!(out.contains(r#"UID="DAO_TEST" Name="Übung" Enabled="1""#));
        assert!(out.contains(r#"UID="DAO_PRC_CP_1" Name="Rückkehr" Enabled="0""#));
        assert!(out.contains("Rückkehr nach Ostagar – Erweiterung"));
        assert!(out.contains("Возвращение в Остагар"));

        let inserted = update_add_ins_xml_enabled(xml, "DAO_NO_ATTR", true).expect("self-closing item found");
        assert!(inserted.contains(r#"UID="DAO_NO_ATTR" Format="1" Enabled="1"/>"#));

        assert_eq!(update_add_ins_xml_enabled(xml, "MISSING_UID", false), None);
    }

    #[test]
    fn set_add_in_enabled_in_profile_generates_and_updates_utf8_add_ins_xml() {
        let root = std::env::temp_dir().join(format!("paragon-addins-utf8-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let game = root.join("game");
        let profile = root.join("profile");

        let manifest_dir = game.join("Addins/dao_prc_cp_1");
        std::fs::create_dir_all(&manifest_dir).unwrap();
        std::fs::write(
            manifest_dir.join("manifest.xml"),
            r#"<?xml version="1.0" encoding="utf-8"?>
<Manifest>
  <AddInsList>
    <AddInItem UID="DAO_PRC_CP_1" ExtendedModuleUID="Single Player" Priority="200" Enabled="1" Format="1">
      <Title DefaultText="Rückkehr nach Ostagar"/>
      <Type>1</Type>
    </AddInItem>
    <AddInItem UID="DAO_PRC_CP_2" ExtendedModuleUID="Single Player" Priority="100" Enabled="1" Format="1">
      <Title DefaultText="Wächter-Festung"/>
      <Type>1</Type>
    </AddInItem>
  </AddInsList>
</Manifest>"#,
        )
        .unwrap();

        set_add_in_enabled_in_profile(&profile, &game, "DAO_PRC_CP_2", false).expect("writes AddIns.xml");
        let written = std::fs::read_to_string(profile.join("Settings/AddIns.xml")).unwrap();
        assert!(written.contains("Rückkehr nach Ostagar"));
        assert!(written.contains(r#"UID="DAO_PRC_CP_2""#));
        assert!(written.contains(r#"Enabled="0""#));

        // Toggling again reads the persisted UTF-8 AddIns.xml from disk and updates it cleanly.
        set_add_in_enabled_in_profile(&profile, &game, "DAO_PRC_CP_2", true).expect("updates AddIns.xml");
        let updated = std::fs::read_to_string(profile.join("Settings/AddIns.xml")).unwrap();
        assert!(updated.contains("Rückkehr nach Ostagar"));
        let items = paragon_formats::addins::read(updated.as_bytes(), "de-de").unwrap();
        assert_eq!(items.len(), 2);
        assert!(items.iter().all(|item| item.enabled));

        let _ = std::fs::remove_dir_all(&root);
    }
}
