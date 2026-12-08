use super::{ACHIEVEMENTS, MAX_ACHIEVEMENTS, NO_ACHIEVEMENT_TARGET};

/// The `UnlockedAt` the rows start from, kept where the table has no such cell (the local set at 0x00486E40, which the
/// getter called at 0x00486F92 writes over).
pub(crate) const FIRST_ACHIEVEMENT_TARGET: i32 = 1;

/// `OnlineFeatures::InitializeOfflineAchievements` (0x00486B80): the `ID`s of the rows of achievements.gda the online
/// layer makes its records of, in the table's order; none with no table (`GdaStore::FindTable`'s null, 0x00486BD7).
/// Only the first 400 rows are read (0x00486BE8 to 0x00486C8C): the rest give no record and do not count for the
/// largest id. A row's record is placed at its id, with its `AchievementID` as its name (0x00487041) and its
/// `UnlockedAt` as its target ([`achievement_target`]). Paragon keeps no array of records: its commands read the row
/// when they need it, which is also what a second run does for a record already made (0x00487385: the unlocked byte and
/// the count are kept).
///
/// Left as it was, each for code the facts store does not hold:
/// - a row for whose `GroupID` (0x781B98A7) the getter answers false gets no record (`JZ` at 0x00486EB3), and one whose
///   `UnlockedAt` the getter leaves unwritten takes the row before's (the local is set once, 0x00486E40, and never
///   again): both rest on what the table's getters by row id answer for a cell (`M2DA::GetStringByRowId` 0x004EBD80,
///   `M2DA::GetIntByRowId` 0x004EBE20);
/// - a row with an id of 400 or more (0x004870A1) or a name of 32 characters or more (0x004870AF) keeps its name and
///   the target its record was constructed with, as does an id no row has: that target is the constructor's
///   (`OnlineFeatures::Achievement::Achievement` 0x00474290, through the resize 0x00485770), taken here as 1;
/// - the record's texts, icon, points and flags and the sorted list (+0x6F00, `std::_Sort` 0x00481B50) are the
///   achievements screen's, which Paragon does not have.
fn offline_achievement_ids(data: &dyn crate::world::game::Data) -> Option<impl Iterator<Item = i32>> {
    let rows = data.m2da_rows(ACHIEVEMENTS, "")?.min(MAX_ACHIEVEMENTS);
    Some((0..rows).filter_map(move |i| data.m2da_row_id(ACHIEVEMENTS, i, "")))
}

/// An achievement's name, the table's `AchievementID` of its row; none for a row without one (no record, 0x0047DAC0),
/// or for a row past the 400 the initialiser reads (0x00486B80).
fn achievement_name(data: &dyn crate::world::game::Data, id: i32) -> Option<String> {
    let unread = data
        .m2da_rows(ACHIEVEMENTS, "")
        .is_some_and(|rows| rows > MAX_ACHIEVEMENTS)
        && offline_achievement_ids(data).is_some_and(|mut ids| !ids.any(|row_id| row_id == id));
    if unread {
        return None;
    }
    data.m2da_string(ACHIEVEMENTS, "AchievementID", id, "")
        .filter(|n| !n.is_empty())
}

/// `OnlineFeatures::UnlockAchievementByIndex` (0x0047DAC0): the record of the id is unlocked (+0x10C, with its name)
/// when it has one (an id below the records' count, 0x0047DB29) whose name is not empty (+0x14, the name's length,
/// 0x0047DB4F); any other id, or a record already unlocked (0x0047DB37), is left as it is. The sending to the online
/// service and its telemetry (`SendOnlineRecords` 0x00474770, `ForScript_SendOnlineTelemetry` 0x0047D4D0) and the
/// answer, which both callers drop, are not kept. With no tables the id alone is kept.
pub(crate) fn unlock_achievement_by_index(
    ui: &mut crate::gui::Interface,
    data: Option<&dyn crate::world::game::Data>,
    id: i32,
) {
    match data {
        None => {
            ui.achievements.insert(id);
        }
        Some(d) => {
            if let Some(name) = achievement_name(d, id) {
                ui.unlock_achievement(id, name);
            }
        }
    }
}

/// The target of an achievement's record, the count that unlocks it: the row's `UnlockedAt` (column 0xE43D219B, read at
/// 0x00486F92), -1 where that is below 0 (`JL` at 0x00487092, stored at 0x0048749B), 1 where the cell is empty.
pub(crate) fn achievement_target(data: &dyn crate::world::game::Data, id: i32) -> i32 {
    match data.m2da_int(ACHIEVEMENTS, "UnlockedAt", id, "") {
        Some(target) if target < 0 => NO_ACHIEVEMENT_TARGET,
        Some(target) => target,
        None => FIRST_ACHIEVEMENT_TARGET,
    }
}

/// The record whose name is the string, as `OnlineFeatures::UnlockAchievementByName` (0x0047D7C0) finds it: the records
/// walked from index 0 up (the loop at 0x0047D810), each the table's row of that `ID` (the initialiser 0x00486B80
/// places a row's record at its id), its `AchievementID` compared exactly (`std::operator==` 0x004C0DE0); so of equal
/// names the smallest id, whatever the rows' order. An empty name finds none (0x0047D7F9).
pub(crate) fn achievement_id(data: &dyn crate::world::game::Data, name: &str) -> Option<i32> {
    offline_achievement_ids(data)?
        .filter(|&id| id >= 0 && achievement_name(data, id).is_some_and(|n| n == name))
        .min()
}

/// The largest `ID` of the achievements table: the online layer's offline loader sizes its array of records to it plus
/// one, so every id from 0 to it has a record. Of the rows the initialiser reads, and never below 0 (the running
/// largest starts at 0, `XOR EBX, EBX` at 0x00486CA8, and only a larger id replaces it, 0x00486CD5).
pub(crate) fn largest_achievement_id(data: &dyn crate::world::game::Data) -> Option<i32> {
    Some(offline_achievement_ids(data)?.fold(0, i32::max))
}
