//! The script command's requirements of the string commands: StringLeft (0x00650170) and StringRight, InsertString
//! (0x006502B0), FindSubString (0x00650550), SubString (0x006503F0), the case changes (0x0064FE30, 0x0064FF30) and
//! SplitString (0x00672EA0), each pushing its result in place of the cells it pops, the cells beneath kept
//! ([`pushed`]). Positions and counts are UTF-16 units taken unsigned. A cell of another type is the dispatch's
//! (`dispatch::a_cell_of_the_wrong_type_ends_the_run`).

use super::*;
use crate::scripting::commands::names::{
    EC_SPLIT_STRING, FIND_SUB_STRING, INSERT_STRING, STRING_LEFT, STRING_LOWER_CASE, STRING_RIGHT, STRING_UPPER_CASE,
    SUB_STRING,
};

/// A cut of a string: the string, the int(s) after it, the text pushed.
struct Cut {
    text: &'static str,
    ints: &'static [i32],
    pushed: &'static str,
}

/// Each case of `command` asserted: its cells the string on top and the ints under it in order, its one string pushed.
fn cuts(command: u16, cases: &[Cut]) {
    for Cut { text, ints, pushed } in cases {
        let cells: Vec<Value> = [st(text)].into_iter().chain(ints.iter().map(|n| I(*n))).collect();
        assert_eq!(
            one_pushed(command, &cells),
            st(pushed),
            "command {command} of {text:?} {ints:?}"
        );
    }
}

/// When a script calls StringLeft or StringRight, popping the string then the count, the script command shall
/// immediately push the first or last count units, the whole string past its length or for a negative count.
/// [STRINGLEFT 0x00650170: the pops at 0x006501C8, 0x00650205; ECString::Left 0x004C30F0 at 0x0065021C]
#[test]
fn string_left_and_right_give_count_units() {
    #[rustfmt::skip]
    cuts(STRING_LEFT, &[
        Cut { text: "abc", ints: &[2], pushed: "ab" },
        Cut { text: "abcd", ints: &[1], pushed: "a" },
        Cut { text: "abcd", ints: &[3], pushed: "abc" },
        Cut { text: "\u{1F600}ab", ints: &[3], pushed: "\u{1F600}a" },
        Cut { text: "\u{1F600}a", ints: &[2], pushed: "\u{1F600}" },
        Cut { text: "abc", ints: &[0], pushed: "" },
        Cut { text: "abc", ints: &[3], pushed: "abc" },
        Cut { text: "abc", ints: &[100], pushed: "abc" },
        Cut { text: "", ints: &[2], pushed: "" },
        Cut { text: "abc", ints: &[-1], pushed: "abc" },
        Cut { text: "abc", ints: &[i32::MIN], pushed: "abc" },
    ]);
    #[rustfmt::skip]
    cuts(STRING_RIGHT, &[
        Cut { text: "abc", ints: &[2], pushed: "bc" },
        Cut { text: "abc", ints: &[-1], pushed: "abc" },
    ]);
}

/// When a script calls InsertString, popping destination, string, position, the script command shall immediately push
/// the destination with the string put before the unit at that position; past its length or negative, unchanged.
/// [INSERTSTRING 0x006502B0: the pops 0x0065030E, 0x0065034A, 0x0065035E; `JA` at 0x004C25D7; 0x004C139F]
#[test]
fn insert_string_puts_the_string_before_the_position() {
    /// A destination, the string, the position, the destination after.
    struct Insert {
        destination: &'static str,
        text: &'static str,
        at: i32,
        after: &'static str,
    }
    #[rustfmt::skip]
    let cases = [
        Insert { destination: "ae", text: "bcd", at: 1, after: "abcde" },
        Insert { destination: "ae", text: "bcd", at: 0, after: "bcdae" },
        Insert { destination: "ad", text: "bc", at: 1, after: "abcd" },
        Insert { destination: "ab", text: "cd", at: 2, after: "abcd" },
        Insert { destination: "", text: "cd", at: 0, after: "cd" },
        Insert { destination: "ad", text: "bc", at: 2, after: "adbc" },
        Insert { destination: "ab", text: "cd", at: 3, after: "ab" },
        Insert { destination: "", text: "cd", at: 1, after: "" },
        Insert { destination: "ab", text: "cd", at: i32::MAX, after: "ab" },
        Insert { destination: "ad", text: "bc", at: 3, after: "ad" },
        Insert { destination: "ab", text: "cd", at: -1, after: "ab" },
        Insert { destination: "ab", text: "cd", at: i32::MIN, after: "ab" },
        Insert { destination: "", text: "cd", at: -1, after: "" },
        Insert { destination: "ad", text: "bc", at: -1, after: "ad" },
        Insert { destination: "\u{1F600}a", text: "b", at: 2, after: "\u{1F600}ba" },
        Insert { destination: "\u{1F600}a", text: "b", at: 3, after: "\u{1F600}ab" },
        Insert { destination: "\u{1F600}a", text: "b", at: 4, after: "\u{1F600}a" },
        Insert { destination: "ab", text: "", at: 0, after: "ab" },
        Insert { destination: "ab", text: "", at: 1, after: "ab" },
        Insert { destination: "ab", text: "", at: 2, after: "ab" },
    ];
    for Insert {
        destination,
        text,
        at,
        after,
    } in cases
    {
        let got = one_pushed(INSERT_STRING, &[st(destination), st(text), I(at)]);
        assert_eq!(got, st(after), "{text:?} into {destination:?} at {at}");
    }
}

/// A search: the string, the one sought, the start, the index.
struct Find {
    text: &'static str,
    sought: &'static str,
    start: i32,
    index: i32,
}

/// When a script calls FindSubString, popping the string, the one sought, then the start, the script command shall
/// immediately push the unit index of the first occurrence at or after the start, case kept, else -1. [FINDSUBSTRING
/// 0x00650550: the pops 0x006505A7, 0x006505DF, 0x006505F9; `wstring::find` 0x004C0FB0, its search 0x004C03F0]
#[test]
fn find_sub_string_gives_the_first_occurrence_from_the_start() {
    #[rustfmt::skip]
    let cases = [
        Find { text: "abc", sought: "ab", start: 0, index: 0 },
        Find { text: "xab", sought: "ab", start: 1, index: 1 },
        Find { text: "abc", sought: "c", start: 0, index: 2 },
        Find { text: "abc", sought: "x", start: 0, index: -1 },
        Find { text: "abc", sought: "a", start: 4, index: -1 },
        Find { text: "abc", sought: "", start: 4, index: -1 },
        Find { text: "abc", sought: "a", start: -1, index: -1 },
        Find { text: "abc", sought: "", start: -1, index: -1 },
        Find { text: "abc", sought: "", start: 0, index: 0 },
        Find { text: "abc", sought: "", start: 2, index: 2 },
        Find { text: "abc", sought: "", start: 3, index: 3 },
        Find { text: "", sought: "", start: 0, index: 0 },
        Find { text: "abcabc", sought: "bc", start: 0, index: 1 },
        Find { text: "abcabc", sought: "bc", start: 1, index: 1 },
        Find { text: "abcabc", sought: "bc", start: 2, index: 4 },
        Find { text: "aaa", sought: "aa", start: 0, index: 0 },
        Find { text: "aaa", sought: "aa", start: 1, index: 1 },
        Find { text: "\u{1F600}ab", sought: "b", start: 0, index: 3 },
        Find { text: "Left", sought: "left", start: 0, index: -1 },
        Find { text: "LEFT", sought: "Left", start: 0, index: -1 },
        Find { text: "xLeft", sought: "Left", start: 0, index: 1 },
        Find { text: "abcx", sought: "bc", start: 2, index: -1 },
        Find { text: "abc", sought: "abcd", start: 0, index: -1 },
        Find { text: "abc", sought: "bc", start: 2, index: -1 },
        Find { text: "abc", sought: "c", start: 3, index: -1 },
        Find { text: "", sought: "a", start: 0, index: -1 },
        Find { text: "Left", sought: "Left", start: 0, index: 0 },
        Find { text: "LeftHand|PlayHit", sought: "Left", start: 0, index: 0 },
        Find { text: "|Left", sought: "Left", start: 0, index: 1 },
        Find { text: "|PlayHit", sought: "Left", start: 0, index: -1 },
    ];
    for Find {
        text,
        sought,
        start,
        index,
    } in cases
    {
        let got = one_pushed(FIND_SUB_STRING, &[st(text), st(sought), I(start)]);
        assert_eq!(got, I(index), "{sought:?} in {text:?} from {start}");
    }
}

/// When a script calls SubString, popping the string, the start, then the count, the script command shall immediately
/// push count units from the start, the rest of the string for a negative or too long count. [SUBSTRING 0x006503F0: the
/// pops 0x00650447, 0x00650483, 0x00650497; `substr` at 0x006504B3, the count unsigned at 0x006504A0]
#[test]
fn sub_string_gives_count_units_from_the_start() {
    #[rustfmt::skip]
    cuts(SUB_STRING, &[
        Cut { text: "abcdef", ints: &[1, 3], pushed: "bcd" },
        Cut { text: "abcdef", ints: &[3, 1], pushed: "d" },
        Cut { text: "abcd", ints: &[0, 4], pushed: "abcd" },
        Cut { text: "abcd", ints: &[2, 1], pushed: "c" },
        Cut { text: "a\u{1F600}bc", ints: &[3, 1], pushed: "b" },
        Cut { text: "abcd", ints: &[1, -1], pushed: "bcd" },
        Cut { text: "abcd", ints: &[1, i32::MIN], pushed: "bcd" },
        Cut { text: "abcd", ints: &[2, 100], pushed: "cd" },
        Cut { text: "abcd", ints: &[0, i32::MAX], pushed: "abcd" },
        Cut { text: "abcd", ints: &[4, 2], pushed: "" },
        Cut { text: "abcd", ints: &[4, -1], pushed: "" },
        Cut { text: "", ints: &[0, 1], pushed: "" },
        Cut { text: "abcd", ints: &[1, 0], pushed: "" },
    ]);
}

/// When a script calls StringUpperCase or StringLowerCase, the script command shall immediately push the string with
/// each ASCII letter of the other case changed and every other unit copied. [STRINGUPPERCASE 0x0064FE30, its rule
/// 0x004C38E0, the test at 0x004C3933; STRINGLOWERCASE 0x0064FF30, its rule 0x004C3A50, the test at 0x004C3AA3]
#[test]
fn the_case_commands_change_ascii_letters_alone() {
    #[rustfmt::skip]
    cuts(STRING_UPPER_CASE, &[
        Cut { text: "abcdefghijklmnopqrstuvwxyz", ints: &[], pushed: "ABCDEFGHIJKLMNOPQRSTUVWXYZ" },
        Cut { text: "aBc", ints: &[], pushed: "ABC" },
        Cut { text: "ab", ints: &[], pushed: "AB" },
        Cut { text: "`{AZ09 _-!@~", ints: &[], pushed: "`{AZ09 _-!@~" },
        Cut { text: "\u{e9}\u{3b1}\u{1F600}a", ints: &[], pushed: "\u{e9}\u{3b1}\u{1F600}A" },
        Cut { text: "abc\u{e9}z", ints: &[], pushed: "ABC\u{e9}Z" },
        Cut { text: "", ints: &[], pushed: "" },
    ]);
    #[rustfmt::skip]
    cuts(STRING_LOWER_CASE, &[
        Cut { text: "ABCDEFGHIJKLMNOPQRSTUVWXYZ", ints: &[], pushed: "abcdefghijklmnopqrstuvwxyz" },
        Cut { text: "AbC", ints: &[], pushed: "abc" },
        Cut { text: "AB", ints: &[], pushed: "ab" },
        Cut { text: "@[az09 _-!`~", ints: &[], pushed: "@[az09 _-!`~" },
        Cut { text: "\u{c9}\u{391}\u{1F600}A", ints: &[], pushed: "\u{c9}\u{391}\u{1F600}a" },
        Cut { text: "ABC\u{c9}Z", ints: &[], pushed: "abc\u{c9}z" },
        Cut { text: "", ints: &[], pushed: "" },
    ]);
}

/// When a script calls SplitString, the script command shall immediately push an empty string array whatever the
/// string, its pieces going into a vector the array is not made from. [SPLITSTRING 0x00672EA0; ScriptArray 0x00A2E5B0
/// stores 0x42 at 0x00A2E5D9]
#[test]
fn split_string_answers_an_empty_array() {
    /// The string array's tag.
    const STRINGS: u8 = 0x42;
    for text in ["a,b,,c", "", "x", "abc", "a,b", ",,,", "a b;c", " , "] {
        assert_eq!(
            one_pushed(EC_SPLIT_STRING, &[st(text)]),
            Value::array(STRINGS, vec![]),
            "{text:?}"
        );
    }
}
