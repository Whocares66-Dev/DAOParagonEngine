use crate::math::Vec3;

/// A mark of the stage area (a waypoint of `SharedCharacterStage`'s object list): its tag (+0xB8), its place (+0x120)
/// and its orientation vector (+0x130).
#[derive(Clone, Debug, PartialEq)]
pub struct StageMark {
    pub tag: String,
    pub place: Vec3,
    pub facing: Vec3,
}

/// The stage's marks as `GameModePartyPicker::GatherStageMarks` (0x0076CC90) files them: by the start of the tag, in
/// any case (`EqualsNoCase(text, n)` 0x004C0B60 on the first n characters), `char_tall` to +0x108, else `char_med` to
/// +0xF8, else `char_short` to +0xE8, else any other `char_` to the named list +0x118.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StageMarks {
    pub short: Vec<StageMark>,
    pub med: Vec<StageMark>,
    pub tall: Vec<StageMark>,
    pub named: Vec<StageMark>,
}

/// The tag starts that file a stage mark (the wide strings at 0x00B1D464, 0x00B1D450, 0x00B1D438 and 0x00B1D42C).
const MARK_TALL: &str = "char_tall";
const MARK_MED: &str = "char_med";
const MARK_SHORT: &str = "char_short";
const MARK_NAMED: &str = "char_";

impl StageMarks {
    /// The filing of `GatherStageMarks` (0x0076CC90): each mark in the stage's order, to the first list its tag's start
    /// names; a mark of none is left out. Then the three stature lists, short, medium and tall, are each put in the
    /// order of their marks' tags (`std::_Sort` 0x0076AD50 by its `Pred`, the tags' own `<`, at 0x0076CE91, 0x0076CED3
    /// and 0x0076CF15), so the figures take the marks by tag whatever order the stage's file lists them in; the named
    /// list keeps the stage's order. Two marks of one tag keep the stage's order (the sort of a list this short is an
    /// insertion sort). The shipped stage (char_stage.are) has named marks only.
    pub fn gather(marks: impl IntoIterator<Item = StageMark>) -> Self {
        let mut lists = Self::default();
        for mark in marks {
            let buckets = [
                (MARK_TALL, &mut lists.tall),
                (MARK_MED, &mut lists.med),
                (MARK_SHORT, &mut lists.short),
                (MARK_NAMED, &mut lists.named),
            ];
            if let Some(list) = buckets.into_iter().find_map(|(prefix, list)| {
                crate::gui::panels::openers::strip_prefix_no_case(&mark.tag, prefix).map(|_| list)
            }) {
                list.push(mark);
            }
        }
        for list in [&mut lists.short, &mut lists.med, &mut lists.tall] {
            // The tags are wide strings in the exe: their order is their UTF-16 units'.
            list.sort_by(|a, b| a.tag.encode_utf16().cmp(b.tag.encode_utf16()));
        }
        lists
    }
}

/// A stage entry as `SortAndPlaceEntries` (0x0076AE90) reads it: its creature (+0x0), its sort key (the `partypicker`
/// row's ID, [`crate::game::party::picker_stage::STAGE_NO_ROW_KEY`] for none), the creature's tag (+0xB8; empty where
/// the id is no creature) and its stature (+0x28: 0 short, 2 tall, anything else medium).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StageEntry {
    pub creature: u32,
    pub key: i32,
    pub tag: String,
    pub stature: i64,
}

/// The stature of an entry that takes the short marks (`SUB EAX, 0x0` at 0x0076B145) and of one that takes the tall
/// (`SUB EAX, 0x2` at 0x0076B14E); any other takes the medium.
const STATURE_SHORT: i64 = 0;
const STATURE_TALL: i64 = 2;

/// `GameModePartyPicker::SortAndPlaceEntries` (0x0076AE90): the entries sorted by key (the sort at 0x0076AEF2, an
/// insertion sort 0x00769F60 by `operator<(PartyPickerEntry, PartyPickerEntry)` 0x007657C0, `a.key < b.key`, so entries
/// of one key keep their order), then each in that order given its place and orientation vector
/// (`CCObject::SetPosition` 0x00695540 and `SetOrientation` 0x00694CE0), answered in the entries' new order. A mark of
/// the named list whose tag less its first five characters (`Right(len - 5)` 0x004C31A0, the `char_`) is the creature's
/// tag in any case (0x0076B05C) is the entry's, and stays free for another; else the next unused mark of its stature's
/// list (each list its own count, 0x0076B293, 0x0076B1F5, 0x0076B157); else the origin and the zero vector (0x0076AF26
/// to 0x0076AF46).
pub fn sort_and_place_entries(entries: &mut [StageEntry], marks: &StageMarks) -> Vec<(Vec3, Vec3)> {
    entries.sort_by_key(|entry| entry.key);
    let (mut short, mut med, mut tall) = (0, 0, 0);
    entries
        .iter()
        .map(|entry| {
            let named = marks.named.iter().find(|m| {
                m.tag
                    .char_indices()
                    .nth(5)
                    .map_or("", |(i, _)| &m.tag[i..])
                    .eq_ignore_ascii_case(&entry.tag)
            });
            let mark = named.or_else(|| {
                let (list, next) = match entry.stature {
                    STATURE_SHORT => (&marks.short, &mut short),
                    STATURE_TALL => (&marks.tall, &mut tall),
                    _ => (&marks.med, &mut med),
                };
                let mark = list.get(*next)?;
                *next += 1;
                Some(mark)
            });
            mark.map_or((Vec3::ZERO, Vec3::ZERO), |m| (m.place, m.facing))
        })
        .collect()
}

#[cfg(test)]
#[path = "marks_tests.rs"]
mod tests;
