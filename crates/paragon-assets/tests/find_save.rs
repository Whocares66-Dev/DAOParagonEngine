//! `SaveGame::FindSave` 0x00645E00 over a folder, through the public API alone (no install).

use std::fs;

/// `FindFiles` (0x00645EEC) lists the slot's `*.das` sorted by `DirectoryEntry::operator<` (the name without regard to case,
/// then size, then time) and `FindSave` tests the front: the smallest name, not the first the folder lists.
#[test]
fn find_save_0x00645e00_takes_the_front_of_the_sorted_listing() {
    let dir = std::env::temp_dir().join(format!("paragon-find-save-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("b.das"), b"x").unwrap();
    fs::write(dir.join("A.DAS"), b"x").unwrap();
    fs::write(dir.join("c.das"), b"x").unwrap();
    let found = paragon_assets::save::slot_file(&dir).unwrap();
    assert_eq!(found.file_name().unwrap().to_string_lossy().to_lowercase(), "a.das");
    // The front alone is tested: an empty smallest name gives none, the next is not tried.
    fs::write(dir.join("A.DAS"), b"").unwrap();
    assert!(paragon_assets::save::slot_file(&dir).is_none());
    let _ = fs::remove_dir_all(&dir);
}
