use crate::gui::views::SaveEntry;

/// The talk-table string of a kind's word: strref 399579 "Auto-save" for an autosave (1), 336243 "Quick Save" for the
/// quicksave (2), 395082 "Post-Campaign Save" (3), none for a manual save (0).
pub fn kind_word(kind: i32) -> Option<u32> {
    match kind {
        1 => Some(399_579),
        2 => Some(336_243),
        3 => Some(395_082),
        _ => None,
    }
}

/// A save's name in the list (the record's `Name`), as the proxy makes it (0x006CF550, its `%ls%ls%ls` at 0x006CF8BB):
/// the kind's word ([`kind_word`]'s text, none for a manual save); with a word, ` (<slot>) - ` after it (0x00B10F74);
/// then the save's own name (the metadata's 16808), else the area's (16800), else `fallback`. So an autosave lists as
/// `Auto-save (2) - Redcliffe`, a manual save with no name as its area. `fallback` is the proxy's string argument,
/// taken here for the save's `.das` file name with its extension (`GatherSaves` 0x006D0A50 gives `AddSaveFileInfo` the
/// entry its `*.das` search found, and the last `%ls` is that entry's name).
pub fn list_name(word: &str, slot: i32, save_name: &str, area: &str, fallback: &str) -> String {
    let rest = [save_name, area]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or(fallback);
    if word.is_empty() {
        rest.to_owned()
    } else {
        format!("{word} ({slot}) - {rest}")
    }
}

/// `SaveLoadProxy::FindNewestSaveOfKind` (0x006CDE50): of a character's saves of the engine's `kind` (0 to 3, the
/// folders of [`super::slot_prefix`]'s prefix, listed by `FindFiles` 0x004C97C0 at 0x006CDF45 sorted by name without
/// regard to
/// case), in that order, each whose time is strictly later than the newest's so far (none: 0, the caller's start at
/// 0x006CF117) becomes the newest (0x006CE0AE to 0x006CE0C1, then 0x006CE0F9 to 0x006CE11D): a save as old as the
/// newest leaves it. `folder_of` gives a save's engine kind and slot folder's name, none for a save of no such folder;
/// the save's time is its `.das`'s write time in seconds (`FindFiles`' entry +0x20), a slot folder whose front `*.das`
/// is a folder or empty having no save listed (paragon-assets's `save::slot_file`, 0x006CE09A, 0x006CE0A4). The caller runs
/// it once a kind, 0 to 3 (`GatherCharacterFolders` 0x006CEFF0, 0x006CF1B8 to 0x006CF230), so the earlier kind keeps a
/// tie.
pub fn find_newest_save_of_kind<'a>(
    newest: &mut Option<&'a SaveEntry>,
    kind: i32,
    saves: &'a [SaveEntry],
    folder_of: impl Fn(&SaveEntry) -> Option<(i32, &str)>,
) {
    let mut listed: Vec<(String, &SaveEntry)> = saves
        .iter()
        .filter_map(|e| {
            let (k, folder) = folder_of(e)?;
            (k == kind).then(|| (folder.to_lowercase(), e))
        })
        .collect();
    listed.sort_by(|a, b| a.0.cmp(&b.0));
    for (_, save) in listed {
        if save.at > newest.map_or(0, |n| n.at) {
            *newest = Some(save);
        }
    }
}

/// What `SaveLoadProxy::SetMode` (0x006D1A50) does after storing the mode: modes 1 and 2 choose the hero and list the
/// saves again (0x006D1A7A, 0x006D1A86), mode 0 empties the list and sets the four selections to -1 (ClearSaves,
/// 0x006D1AA4), any other value does nothing more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModeEffect {
    Refresh,
    Clear,
    Nothing,
}

/// The mode of neither screen, which the screen's close sets (`PUSH 0x0` at 0x0072DFC0 in `GUISaveLoad::Close`
/// 0x0072DFB0; `TEST EAX, EAX` at 0x006D1AA2 in SetMode).
pub const MODE_NONE: i32 = 0;
/// The save screen's mode (`CMP EAX, 1` at 0x006D1A83).
pub const MODE_SAVE: i32 = 1;
/// The load screen's mode (`CMP EAX, 2` at 0x006D1A77 in SetMode 0x006D1A50 and at 0x006CF8FC in `AddSaveFileInfo`
/// 0x006CF550).
pub const MODE_LOAD: i32 = 2;

/// [`ModeEffect`] of a mode: the load mode is tested at 0x006D1A77 and the save mode at 0x006D1A83, both refreshing;
/// mode 0 clears (0x006D1AA4).
pub fn mode_effect(mode: i32) -> ModeEffect {
    match mode {
        MODE_LOAD | MODE_SAVE => ModeEffect::Refresh,
        MODE_NONE => ModeEffect::Clear,
        _ => ModeEffect::Nothing,
    }
}

/// Whether a save's story text is read into the list: only in the load mode, the mode attribute (+0xAC) equal to
/// [`MODE_LOAD`] (`SaveLoadProxy::AddSaveFileInfo`, `CMP EAX, 2` at 0x006CF8FC).
pub fn story_listed(mode: i32) -> bool {
    mode == MODE_LOAD
}

/// The lists' order: the newest first.
pub fn newest_first(entries: &mut [SaveEntry]) {
    entries.sort_by_key(|e| std::cmp::Reverse(e.at));
}

/// `SaveLoadProxy::AddHero` (0x006CEA00): a hero, whose newest save is of time `at`, goes into the list before the
/// first hero strictly older (0x006CEF58 to 0x006CEF6A, `InsertAt` 0x006CEF86), else at its end (0x006CEFA5,
/// 0x006CEFCC): the list stays newest first, a hero as new as one listed going after it.
pub fn add_hero(heroes: &mut Vec<(u64, crate::gui::views::HeroEntry)>, at: u64, hero: crate::gui::views::HeroEntry) {
    let index = heroes
        .iter()
        .position(|(listed, _)| at > *listed)
        .unwrap_or(heroes.len());
    heroes.insert(index, (at, hero));
}

/// The character folders' names in the order the hero list takes them: by name without regard to case, one for the
/// names alike.
pub fn hero_folders(names: &mut Vec<String>) {
    names.sort_by_cached_key(|n| n.to_lowercase());
    names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
}
