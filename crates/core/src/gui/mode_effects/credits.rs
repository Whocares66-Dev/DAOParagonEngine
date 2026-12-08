//! Credits file names, line counts, and pregame credits messages.

/// The credits file's name (`GameModePregame::MakeCreditsFileName` 0x0064CD70): the name lowercased
/// (`String::ToLowerAscii` 0x0064CE01, A to Z only) with its spaces removed (`ReplaceAll` 0x0064CE49), then `_`, the
/// client options' language (+0x118; empty where there are no options) and `.cre`.
pub fn credits_file_name(name: &str, language: &str) -> String {
    let mut file_name = String::with_capacity(name.len() + language.len() + "_".len() + ".cre".len());
    file_name.extend(name.chars().filter(|&c| c != ' ').map(|c| c.to_ascii_lowercase()));
    file_name.push('_');
    file_name.push_str(language);
    file_name.push_str(".cre");
    file_name
}

/// The carriage return a credits newline starts with, compared at 0x0071F8D0 (`CMP word ptr [ESI + ECX*0x2], 0xd`).
const CREDITS_NEWLINE_CR: u16 = 0xD;

/// The line feed a credits newline ends with, compared at 0x0071F8D7 (`CMP word ptr [ESI + ECX*0x2 + 0x2], 0xa`).
const CREDITS_NEWLINE_LF: u16 = 0xA;

/// The credits text's CR LF pairs (`GUI::GUICredits::CountNewlines` 0x0071F8B0, `GUICredits.CreditsNewlines`): each
/// position below the last (0x0071F8CA, 0x0071F8E5) whose unit is a CR (0x0071F8D0) and whose next is an LF
/// (0x0071F8D7), stepping one unit at a time (0x0071F8E2).
///
/// Left: the exe picks the text's inline or heap buffer by its capacity (0x0071F8B4), `std::wstring`'s storage, where
/// this takes a slice; and for an empty text its `length - 1` wraps (0x0071F8CA, only a zero result skips the loop at
/// 0x0071F8CD), so it scans memory past the text, which no slice can give: an empty text counts 0 here.
pub fn count_newlines(units: &[u16]) -> usize {
    units
        .windows(2)
        .filter(|pair| *pair == [CREDITS_NEWLINE_CR, CREDITS_NEWLINE_LF])
        .count()
}

/// The credits' first entry, the base game's (`RefreshCreditEntries` 0x0064D7A0 pushes `MakeCreditsFileName(L"dao")`,
/// the literal `dao` at 0x00AEB428, pushed at 0x0064D868).
pub const BASE_CREDITS_ENTRY: &str = "dao";

/// The credits file `CClientExoApp::ReturnToStartMenu` (0x005DD310) gives the credits scene with bShowCredits: the base
/// game's (`MakeCreditsFileName(L"dao")`, the literal at 0x00AEB428, CALL at 0x005DD426), replaced by the module's own
/// (`module`, its name: `CCModule::ForScript_GetName` 0x0051B370 at 0x005DD452, `MakeCreditsFileName` at 0x005DD465)
/// where there is a module (`GetModule` 0x005D4FC0, `JZ` at 0x005DD449) and the resource manager has that file
/// (`ECResMan::ResMan::HasResource` 0x004C5E40 at 0x005DD48A, `JZ` at 0x005DD491; the copy at 0x005DD49C).
pub fn return_to_start_menu_credits_name(
    module: Option<&str>,
    language: &str,
    has_resource: impl Fn(&str) -> bool,
) -> String {
    module
        .map(|name| credits_file_name(name, language))
        .filter(|file| has_resource(file))
        .unwrap_or_else(|| credits_file_name(BASE_CREDITS_ENTRY, language))
}

/// One entry of the credits' list (`GameModePregame` +0x9C, the display names, and +0xB8, the file names, grown
/// together).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreditEntry {
    /// The name the start menu shows (the talk-table string 0x63788 for the base game, 0x0064D81F; an add-in's
    /// `AddInRecord::GetLocalizedText` 0x005EDEE0 at 0x0064D9D1).
    pub title: String,
    /// The credits file (`MakeCreditsFileName`, 0x0064CD70), which the scene finds by name when it shows
    /// (`GUICredits::OnShow` 0x0071FBC0 looks the +0xF8 name up as a resource).
    pub file_name: String,
}

/// `HandleMessage_RefreshCreditEntriesMessage` (0x0064D7A0): the list is cleared, the base game's entry pushed
/// (`base_title`, the string 0x63788; the file of `dao`), then every add-in of the add-in manager's list in its order
/// (`(name, title)`, the record's +0x1C and its localized text) that has a credits resource is pushed after it: its
/// name lowercased (0x004C3970, A to Z only) makes the file name (0x0064D978), and `has_resource` is the resource
/// manager's `HasResource` (0x004C5E40, 0x0064D99E). No test of the add-in being enabled or loaded is made: the loop
/// reads every record (count at 0x0064D8EF to 0x0064D90E).
pub fn handle_message_refresh_credit_entries_message(
    base_title: &str,
    add_ins: &[(&str, &str)],
    language: &str,
    has_resource: impl Fn(&str) -> bool,
) -> Vec<CreditEntry> {
    let mut entries = vec![CreditEntry {
        title: base_title.to_string(),
        file_name: credits_file_name(BASE_CREDITS_ENTRY, language),
    }];
    for (name, title) in add_ins {
        let file_name = credits_file_name(name, language);
        if has_resource(&file_name) {
            entries.push(CreditEntry {
                title: (*title).to_string(),
                file_name,
            });
        }
    }
    entries
}

/// `HandleMessage_ShowCreditsMessage` (0x0064D050): the entry `n` of the entries' list names the credits (its file
/// name) and `+0x95` is set to `n != 0` (the entry's name copied into the scene at +0xF8 at 0x0064D0A2, the flag set at
/// 0x0064D0C5); `n` at or past the list's size (compared unsigned, `JAE` at 0x0064D09F, so a negative `n` too) does
/// nothing. Returns the entry's file name and the music object's chargen flag, none where the message does nothing.
pub fn handle_message_show_credits_message(entries: &[CreditEntry], n: i32) -> Option<(&str, bool)> {
    let entry = entries.get(usize::try_from(n).ok()?)?;
    Some((&entry.file_name, n != 0))
}
