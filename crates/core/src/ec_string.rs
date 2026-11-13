//! The engine's wide string helpers (`ECBase::ECString`) that Paragon's text goes through as the exe's does.

/// The set most of `ECString::Trim`'s callers pass (the wide string at 0x00ADEE0C: a space and a tab), among them
/// `HandleMessage_InvokeCallbackMessage` (0x0060ED90), `GdaTables::LoadAnimNames` (0x005CB5C2),
/// `CCVisualEffect::LoadFromRow` (0x007EA809) and `SaveLoadProxy::RefreshHeroes` (0x006CFB60).
pub const SPACE_AND_TAB: [char; 2] = [' ', '\t'];

/// `ECBase::ECString::Trim` (0x004C3310): the text from its first character not in `chars` (`find_first_not_of(chars, 0)`,
/// 0x004C10C0 at 0x004C3325) through its last one (`find_last_not_of(chars, npos)`, 0x004C1120 at 0x004C3331), cut by
/// `substr(first, last + 1 - first)` (0x004C3250 at 0x004C3348). Only the ends are cut; what lies between is kept as it
/// is. An empty set cuts nothing (0x004C06E0 answers the first position when the set's length is 0, 0x004C0736).
///
/// Where every character is in the set (the empty text among them) both searches answer npos, and `substr(npos, 1)` is
/// past the text's end: the exe's `substr` throws `std::out_of_range` there. That is `None`. The first search alone
/// decides it (0x004C06E0 answers -1 at 0x004C0770, which no text's length reaches), whatever the second answers.
/// 0x004C3250 is `std::wstring::substr` by the decompile's name for the call at 0x004C3348, the one `console_execute`
/// meets at 0x00842678. [I: 0x004C1120 is known here by its shape only, 0x004C10C0's twenty instructions over
/// 0x004C0780 where that one is over 0x004C06E0, called with npos: the library's `find_last_not_of`.]
///
/// The exe compares UTF-16 units; the sets its callers pass are ASCII, which no surrogate pair or multi-byte character
/// holds, so cutting a `str` at chars gives the same text.
pub fn trim<'a>(text: &'a str, chars: &[char]) -> Option<&'a str> {
    let first = text.find(|c| !chars.contains(&c))?;
    let last = text.rfind(|c| !chars.contains(&c))?;
    let end = last + text[last..].chars().next().map_or(0, char::len_utf8);
    Some(&text[first..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x004C3310: the start is cut up to the first character not in the set (`find_first_not_of(chars, 0)`, 0x004C10C0).
    #[test]
    fn trim_cuts_set_characters_at_the_start() {
        assert_eq!(trim("  \tname", &SPACE_AND_TAB), Some("name"));
    }

    /// 0x004C3310: the end is cut back to the last character not in the set (`find_last_not_of(chars, npos)`, 0x004C1120;
    /// the count `last + 1 - first`, 0x004C3336-0x004C333D).
    #[test]
    fn trim_cuts_set_characters_at_the_end() {
        assert_eq!(trim("name\t  ", &SPACE_AND_TAB), Some("name"));
        assert_eq!(trim(" \tn\t ", &SPACE_AND_TAB), Some("n"));
    }

    /// 0x004C3310: what lies between the first and the last character not in the set is kept as it is (substr 0x004C3250).
    #[test]
    fn trim_keeps_set_characters_between_the_ends() {
        assert_eq!(trim(" a \t b ", &SPACE_AND_TAB), Some("a \t b"));
    }

    /// 0x004C06E0 compares each character with every one of the set: any of them, in any order, is cut.
    #[test]
    fn trim_cuts_any_character_of_the_set_in_any_mix() {
        assert_eq!(trim("xyyxabcyx", &['x', 'y']), Some("abc"));
        assert_eq!(trim("\t \t a \t ", &SPACE_AND_TAB), Some("a"));
    }

    /// 0x004C3310 with the callers' set (0x00ADEE0C, a space and a tab): a newline or carriage return is not cut.
    #[test]
    fn trim_cuts_nothing_outside_the_set() {
        assert_eq!(trim("\n a \r", &SPACE_AND_TAB), Some("\n a \r"));
        assert_eq!(trim(" \r\na\n\t", &SPACE_AND_TAB), Some("\r\na\n"));
    }

    /// 0x004C3310: a text with no set character at either end comes back whole.
    #[test]
    fn trim_answers_the_whole_text_when_no_end_is_in_the_set() {
        assert_eq!(trim("a b", &SPACE_AND_TAB), Some("a b"));
    }

    /// 0x004C06E0 with a set of length 0 answers the start position (0x004C0736): an empty set cuts nothing.
    #[test]
    fn trim_with_an_empty_set_cuts_nothing() {
        assert_eq!(trim(" a ", &[]), Some(" a "));
    }

    /// 0x004C3310: a text of only set characters, or none, leaves both searches at npos, and `substr(npos, 1)` (0x004C3348)
    /// throws `std::out_of_range`.
    #[test]
    fn trim_of_only_set_characters_or_nothing_is_none() {
        assert_eq!(trim(" \t \t", &SPACE_AND_TAB), None);
        assert_eq!(trim("", &SPACE_AND_TAB), None);
        assert_eq!(trim("", &[]), None);
    }
}
//! The engine's wide string helpers (`ECBase::ECString`) that Paragon's text goes through as the exe's does.

/// The set most of `ECString::Trim`'s callers pass (the wide string at 0x00ADEE0C: a space and a tab), among them
/// `HandleMessage_InvokeCallbackMessage` (0x0060ED90), `GdaTables::LoadAnimNames` (0x005CB5C2),
/// `CCVisualEffect::LoadFromRow` (0x007EA809) and `SaveLoadProxy::RefreshHeroes` (0x006CFB60).
pub const SPACE_AND_TAB: [char; 2] = [' ', '\t'];

/// `ECBase::ECString::Trim` (0x004C3310): the text from its first character not in `chars` (`find_first_not_of(chars, 0)`,
/// 0x004C10C0 at 0x004C3325) through its last one (`find_last_not_of(chars, npos)`, 0x004C1120 at 0x004C3331), cut by
/// `substr(first, last + 1 - first)` (0x004C3250 at 0x004C3348). Only the ends are cut; what lies between is kept as it
/// is. An empty set cuts nothing (0x004C06E0 answers the first position when the set's length is 0, 0x004C0736).
///
/// Where every character is in the set (the empty text among them) both searches answer npos, and `substr(npos, 1)` is
/// past the text's end: the exe's `substr` throws `std::out_of_range` there. That is `None`.
///
/// The exe compares UTF-16 units; the sets its callers pass are ASCII, which no surrogate pair or multi-byte character
/// holds, so cutting a `str` at chars gives the same text.
pub fn trim<'a>(text: &'a str, chars: &[char]) -> Option<&'a str> {
    let first = text.find(|c| !chars.contains(&c))?;
    let last = text.rfind(|c| !chars.contains(&c))?;
    let end = last + text[last..].chars().next().map_or(0, char::len_utf8);
    Some(&text[first..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x004C3310: the start is cut up to the first character not in the set (`find_first_not_of(chars, 0)`, 0x004C10C0).
    #[test]
    fn trim_cuts_set_characters_at_the_start() {
        assert_eq!(trim("  \tname", &SPACE_AND_TAB), Some("name"));
    }

    /// 0x004C3310: the end is cut back to the last character not in the set (`find_last_not_of(chars, npos)`, 0x004C1120;
    /// the count `last + 1 - first`, 0x004C3336-0x004C333D).
    #[test]
    fn trim_cuts_set_characters_at_the_end() {
        assert_eq!(trim("name\t  ", &SPACE_AND_TAB), Some("name"));
        assert_eq!(trim(" \tn\t ", &SPACE_AND_TAB), Some("n"));
    }

    /// 0x004C3310: what lies between the first and the last character not in the set is kept as it is (substr 0x004C3250).
    #[test]
    fn trim_keeps_set_characters_between_the_ends() {
        assert_eq!(trim(" a \t b ", &SPACE_AND_TAB), Some("a \t b"));
    }

    /// 0x004C06E0 compares each character with every one of the set: any of them, in any order, is cut.
    #[test]
    fn trim_cuts_any_character_of_the_set_in_any_mix() {
        assert_eq!(trim("xyyxabcyx", &['x', 'y']), Some("abc"));
        assert_eq!(trim("\t \t a \t ", &SPACE_AND_TAB), Some("a"));
    }

    /// 0x004C3310 with the callers' set (0x00ADEE0C, a space and a tab): a newline or carriage return is not cut.
    #[test]
    fn trim_cuts_nothing_outside_the_set() {
        assert_eq!(trim("\n a \r", &SPACE_AND_TAB), Some("\n a \r"));
        assert_eq!(trim(" \r\na\n\t", &SPACE_AND_TAB), Some("\r\na\n"));
    }

    /// 0x004C3310: a text with no set character at either end comes back whole.
    #[test]
    fn trim_answers_the_whole_text_when_no_end_is_in_the_set() {
        assert_eq!(trim("a b", &SPACE_AND_TAB), Some("a b"));
    }

    /// 0x004C06E0 with a set of length 0 answers the start position (0x004C0736): an empty set cuts nothing.
    #[test]
    fn trim_with_an_empty_set_cuts_nothing() {
        assert_eq!(trim(" a ", &[]), Some(" a "));
    }

    /// 0x004C3310: a text of only set characters, or none, leaves both searches at npos, and `substr(npos, 1)` (0x004C3348)
    /// throws `std::out_of_range`.
    #[test]
    fn trim_of_only_set_characters_or_nothing_is_none() {
        assert_eq!(trim(" \t \t", &SPACE_AND_TAB), None);
        assert_eq!(trim("", &SPACE_AND_TAB), None);
        assert_eq!(trim("", &[]), None);
    }
}
