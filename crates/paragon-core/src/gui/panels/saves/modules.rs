/// [`crate::trim`] with its callers' set here, a space and a tab (0x00ADEE0C). A text of only those is the empty one,
/// which matches no module's name.
fn trim(s: &str) -> &str {
    crate::trim(s, &crate::SPACE_AND_TAB)
}

/// A list as `ECString::Split` (0x004C4C20) makes one: the pieces between separators, in order, an empty piece left
/// out. The delimiter string is a set, any of its characters cutting (`find_first_of`, 0x004C1090 into 0x004C05B0), and
/// an empty set cuts nowhere. The exe compares UTF-16 units; the separators passed here are ASCII (',' 0x00AE8300,
/// ';' 0x00B055B0), which no surrogate pair or multi-byte character contains, so cutting a `str` at chars gives the
/// same pieces.
pub(super) fn pieces<'a>(list: &'a str, separators: &'a [char]) -> impl Iterator<Item = &'a str> {
    list.split(separators).filter(|p| !p.is_empty())
}

/// SaveLoadProxy::RefreshHeroes compares complete, trimmed tokens with case.
fn required_tags(overrides: &str) -> impl Iterator<Item = &str> {
    pieces(overrides, &[MODULE_LIST_SEPARATOR]).map(trim)
}

/// Whether the hero import's list leaves a hero out, `SaveLoadProxy::RefreshHeroes(1)` (0x006CFB60) on the hero's
/// newest save's metadata. `modules` and `overrides` are that metadata's ModuleList (0x41A9, "single player;") and
/// ModuleOverrides (0x41AA, "SP;"); `current` the module being played (`CCModule::ForScript_GetName`), none before one
/// is loaded; `table` the rows of the ModuleOverrides table as (ModuleName 0xC9112DDA, the column 0x4612C7F7), none
/// where the install has no such table (`GdaStore::FindTableByName` 0x004E0590 answers none).
/// - A save whose metadata has no ModuleList stays (0x006CFB60's `HasField(0x41A9)`, at 0x006CFD27; a field present and
///   empty reads as absent, since core's `SaveMeta` keeps no presence; the engine writes none such).
/// - The table's rows of the module played (the name trimmed, compared as the wide strings are, with case) give the
///   overrides it allows, each row's split at ',' (0x00AE8300) added to one list; the save's own overrides, split at
///   ';' (0x00B055B0) and trimmed, must each be in it or the hero is left out (0x006D0040). A module with a row is
///   judged by its overrides alone.
/// - A module with no row (or no table) is judged by the ModuleList: the hero is left out when it holds the module's
///   name as a substring (`std::wstring::find`, after the label at 0x006D0075), where a module is loaded.
pub fn import_leaves_out(
    modules: &str,
    overrides: &str,
    current: Option<&str>,
    table: Option<&[(String, String)]>,
) -> bool {
    if modules.is_empty() {
        return false;
    }
    let name = current.unwrap_or_default();
    let mut found = false;
    let mut allowed: Vec<&str> = Vec::new();
    for (module, value) in table.unwrap_or_default() {
        if trim(module) == name {
            found = true;
            allowed.extend(pieces(value, &[',']).map(trim));
        }
    }
    if found {
        return required_tags(overrides).any(|o| !allowed.contains(&o));
    }
    current.is_some() && modules.contains(name)
}

/// The module list's separator (the wide string at 0x00B055B0).
pub(super) const MODULE_LIST_SEPARATOR: char = ';';
/// The tag a single-player module has when no ModuleOverrides row gives one (the wide string at 0x00B055B4).
pub(super) const SINGLE_PLAYER_TAG: &str = "SP";
/// The module whose tag is [`SINGLE_PLAYER_TAG`] (the narrow string 0x0062A5A6 builds in 0x0062A560).
pub(super) const SINGLE_PLAYER_MODULE: &str = "single player";

/// `CreatureAbilities::GetModuleListWithCurrent` (0x0062A3B0): the list a metadata's ModuleList (0x41A9) holds.
/// `stored` is the hero's list (`CreatureAbilities` +0x104) and `module` the module being played
/// (`CCModule::ForScript_GetName`). A list that holds the name anywhere (`std::wstring::find`, a substring) is answered
/// as it is; else the name and a separator are added, a separator first where the list is not empty and does not end in
/// one. The engine stores that first separator back into the hero's list (0x0062A4B7), so `stored` is changed the same
/// way.
pub fn get_module_list_with_current(stored: &mut String, module: &str) -> String {
    if stored.contains(module) {
        return stored.clone();
    }
    append_to_list(stored, module)
}

/// `item` and a separator added to a stored list, a separator first where the list is not empty and does not end in
/// one; the engine stores that first separator back into the stored list, so it is pushed there.
fn append_to_list(stored: &mut String, item: &str) -> String {
    if !stored.is_empty() && !stored.ends_with(MODULE_LIST_SEPARATOR) {
        stored.push(MODULE_LIST_SEPARATOR);
    }
    format!("{stored}{item}{MODULE_LIST_SEPARATOR}")
}

/// `CreatureAbilities::GetModuleOverrideListWithCurrent` (0x0062A560): the list a metadata's ModuleOverrides (0x41AA)
/// holds. `stored` is the hero's list (+0x120) and `tag` the module's ([`module_override_tag`]). A module with no tag
/// answers the stored list as it is (0x0062A733). Vanilla appends even an existing tag after each reload.
/// Import checks only membership, so keep existing history intact and append only a new requirement.
pub(super) fn get_module_override_list_with_current(stored: &mut String, tag: &str) -> String {
    let current = trim(tag);
    if tag.is_empty() || required_tags(stored).any(|existing| existing == current) {
        return stored.clone();
    }
    append_to_list(stored, tag)
}

/// The module list (0x3FD3) and override list (0x3FD4) a creature with party data writes in its own struct
/// (`CreatureAbilities::SaveQuickbars` 0x0062B1E0, 0x0062B47B..0x0062B506): its stored `names` and `overrides` with the
/// module being played and its tag added ([`get_module_list_with_current`], `get_module_override_list_with_current`).
/// The separator the engine stores back into the creature's lists changes neither function's answer for a later call,
/// so the stored lists are taken as they are.
pub fn save_quickbars_module_lists(names: &str, overrides: &str, module: &str, tag: &str) -> (String, String) {
    (
        get_module_list_with_current(&mut names.to_owned(), module),
        get_module_override_list_with_current(&mut overrides.to_owned(), tag),
    )
}

/// The module's override tag as 0x0062A560 finds it: "SP" for the single-player module (compared without regard to
/// case), then, where the install has a ModuleOverrides table, the tag column (0x634D845D) of each row whose ModuleName
/// (0xC9112DDA, trimmed) equals the module's without regard to case, the last such row's standing; empty where nothing
/// gave one. `table`: the rows as (ModuleName, tag), none where there is no such table.
pub fn module_override_tag(module: &str, table: Option<&[(String, String)]>) -> String {
    let mut tag = String::new();
    if module.eq_ignore_ascii_case(SINGLE_PLAYER_MODULE) {
        tag = SINGLE_PLAYER_TAG.to_owned();
    }
    if let Some(row_tag) = module_row(module, table.unwrap_or_default()) {
        row_tag.clone_into(&mut tag);
    }
    tag
}

/// The value of the last ModuleOverrides row whose ModuleName, trimmed, is the module's without regard to case.
/// `table`: the rows as (ModuleName, value).
fn module_row<'a>(module: &str, table: &'a [(String, String)]) -> Option<&'a str> {
    table
        .iter()
        .rev()
        .find(|(name, _)| trim(name).eq_ignore_ascii_case(module))
        .map(|(_, value)| value.as_str())
}

/// What the names of a module's own interface files start with (`ep1_` for Awakening), empty for a module with no
/// ModuleOverrides row. `table`: the rows as (ModuleName, the prefix column 0x8CB2BE08).
///
/// inferred: the column's values are what the Xbox 360 game's campaign movies start with (`ep1_levelup.gfx`,
/// `gib_map.gfx`); no reader of it is known.
pub fn module_file_prefix(module: &str, table: Option<&[(String, String)]>) -> String {
    module_row(module, table.unwrap_or_default())
        .unwrap_or_default()
        .to_owned()
}

/// The creation screen's ImportEnabled after `RefreshHeroesForImportMessage` (0x006D08A0): an empty hero list sets it
/// to 0 (the screen's attribute, +0xC8, through its vtable +0x54), a list with heroes leaves it as it was.
pub fn import_enabled_after_refresh(enabled: bool, heroes_left: usize) -> bool {
    enabled && heroes_left > 0
}
