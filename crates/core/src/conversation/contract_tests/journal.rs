//! The conversation's requirements: the records the journal keeps of the conversations (`Journal::BeginConversationRecord`
//! 0x006F4A40, `AddConversationLine` 0x006F25E0, `AddPlayerConversationLine` 0x006F26B0, and their replay from a save in
//! `Journal::ReadFromSave` 0x006F7290), which the dialogue mode writes as a dialogue begins and as each line and reply is
//! said.

use crate::world::plots::journal::{JOURNAL_CONVERSATIONS, Journal};
use crate::world::worldmap::NO_STRING;

/// `Journal::AddConversationLine` (0x006F25E0): with no record (the list at +0x188 empty, 0x006F2614/0x006F2622) nothing is
/// added and no record is made.
#[test]
fn add_conversation_line_adds_nothing_with_no_record() {
    let mut journal = crate::world::plots::journal::Journal::default();
    journal.add_conversation_line(7, 8);
    assert!(journal.conversations.is_empty());
}

/// `Journal::AddConversationLine` (0x006F25E0): the line goes to the first record (0x006F267C), the newest
/// (`BeginConversationRecord` 0x006F4A40 puts it at the front); the older one is untouched.
#[test]
fn add_conversation_line_adds_to_the_newest_record() {
    let mut journal = crate::world::plots::journal::Journal::default();
    journal.begin_conversation();
    journal.add_conversation_line(1, 2);
    journal.begin_conversation();
    journal.add_conversation_line(3, 4);
    let expected: Vec<Vec<[u32; 3]>> = vec![vec![[3, 4, 0]], vec![[1, 2, 0]]];
    assert_eq!(journal.conversations, expected);
}

/// `Journal::AddConversationLine` (0x006F25E0): the line keeps the speaker's name strref and the line's as given, its
/// Player flag 0 (`ConversationLine::ConversationLine` 0x006ECFE0, 0x006ED059).
#[test]
fn add_conversation_line_keeps_both_strrefs_and_no_player_flag() {
    let mut journal = crate::world::plots::journal::Journal::default();
    journal.begin_conversation();
    journal.add_conversation_line(100_912, 12_194);
    journal.add_conversation_line(NO_STRING, 0);
    assert_eq!(journal.conversations[0], [[100_912u32, 12_194, 0], [NO_STRING, 0, 0]]);
}

/// `Journal::AddConversationLine` (0x006F25E0): lines are pushed at the end (0x006F2697), so a record keeps NPC lines and
/// replies (`AddPlayerConversationLine` 0x006F26B0) in the order said.
#[test]
fn add_conversation_line_appends_in_the_order_said() {
    let mut journal = crate::world::plots::journal::Journal::default();
    journal.begin_conversation();
    journal.add_conversation_line(5, 10);
    journal.add_player_line(11);
    journal.add_conversation_line(6, 12);
    assert_eq!(journal.conversations[0], [[5u32, 10, 0], [0, 11, 1], [6, 12, 0]]);
}

/// `Journal::AddPlayerConversationLine` (0x006F26B0): with no record (+0x188 empty, 0x006F26F2/0x006F2700) nothing is added
/// and no record is made.
#[test]
fn add_player_conversation_line_adds_nothing_with_no_record() {
    let mut journal = crate::world::plots::journal::Journal::default();
    journal.add_player_line(9);
    assert!(journal.conversations.is_empty());
}

/// `Journal::AddPlayerConversationLine` (0x006F26B0): the line goes at the end of the first record, the newest (0x006F27B1,
/// push_back 0x006F27CC); the older one is untouched.
#[test]
fn add_player_conversation_line_appends_to_the_newest_record() {
    let mut journal = crate::world::plots::journal::Journal::default();
    journal.begin_conversation();
    journal.add_conversation_line(1, 2);
    journal.begin_conversation();
    journal.add_conversation_line(3, 4);
    journal.add_player_line(5);
    let expected: Vec<Vec<[u32; 3]>> = vec![vec![[3, 4, 0], [0, 5, 1]], vec![[1, 2, 0]]];
    assert_eq!(journal.conversations, expected);
}

/// `Journal::AddPlayerConversationLine` (0x006F26B0): the line is `ConversationLine(line)` (0x006ED1C0): the line strref as
/// given, Speaker 0 (0x006ED1F8) and Player 1 (0x006ED23D).
#[test]
fn add_player_conversation_line_is_speaker_0_with_the_player_flag() {
    let mut journal = crate::world::plots::journal::Journal::default();
    journal.begin_conversation();
    journal.add_player_line(12_233);
    assert_eq!(journal.conversations[0], [[0u32, 12_233, 1]]);
}

/// `Journal::AddPlayerConversationLine` (0x006F26B0): the controlled creature's name it copies (0x006F271D-0x006F2760) never
/// reaches the line (the constructor at 0x006F2785 takes the line strref alone), so every reply keeps Speaker 0, whatever
/// speakers the NPC lines around it name.
#[test]
fn add_player_conversation_line_never_names_a_speaker() {
    let mut journal = crate::world::plots::journal::Journal::default();
    journal.begin_conversation();
    journal.add_conversation_line(100_912, 1);
    journal.add_player_line(2);
    journal.add_conversation_line(100_913, 3);
    journal.add_player_line(4);
    let speakers: Vec<u32> = journal.conversations[0]
        .iter()
        .filter(|l| l[2] != 0)
        .map(|l| l[0])
        .collect();
    assert_eq!(speakers, [0, 0]);
}

/// `Journal::BeginConversationRecord` (0x006F4A40): a new empty record goes in at index 0 (InsertAt at 0x006F4AB0), the
/// records there following it unchanged and in order.
#[test]
fn begin_conversation_record_puts_an_empty_record_first() {
    let mut journal = crate::world::plots::journal::Journal::default();
    journal.begin_conversation();
    journal.add_conversation_line(1, 2);
    journal.begin_conversation();
    journal.add_conversation_line(3, 4);
    journal.begin_conversation();
    let expected: Vec<Vec<[u32; 3]>> = vec![vec![], vec![[3, 4, 0]], vec![[1, 2, 0]]];
    assert_eq!(journal.conversations, expected);
}

/// `Journal::Journal` (0x006F6350) stores the conversations' cap 0x19 at +0x1E8 (0x006F6577).
#[test]
fn journal_caps_conversations_at_25() {
    let mut journal = crate::world::plots::journal::Journal::default();
    for i in 0..30 {
        journal.begin_conversation();
        journal.add_conversation_line(i, i);
    }
    assert_eq!(journal.conversations.len(), 25);
    assert_eq!(JOURNAL_CONVERSATIONS, 25);
}

/// `Journal::BeginConversationRecord` (0x006F4A40): past the cap (+0x1E8, 25 from 0x006F6350; `JBE` at 0x006F4AD9) the last
/// record, the oldest, is dropped until the cap is held, so the newest 25 stay.
#[test]
fn begin_conversation_record_drops_the_oldest_past_the_cap() {
    let mut journal = crate::world::plots::journal::Journal::default();
    for i in 0..=JOURNAL_CONVERSATIONS as u32 {
        journal.begin_conversation();
        journal.add_conversation_line(i, i);
    }
    assert_eq!(journal.conversations.len(), JOURNAL_CONVERSATIONS);
    let newest = JOURNAL_CONVERSATIONS as u32;
    assert_eq!(journal.conversations[0], [[newest, newest, 0]]);
    assert_eq!(journal.conversations[JOURNAL_CONVERSATIONS - 1], [[1u32, 1, 0]]);
}

/// `Journal::BeginConversationRecord` (0x006F4A40): at the cap after the insert none is dropped (`JBE` at 0x006F4AD9 taken).
#[test]
fn begin_conversation_record_keeps_all_up_to_the_cap() {
    let mut journal = crate::world::plots::journal::Journal::default();
    for i in 0..JOURNAL_CONVERSATIONS as u32 {
        journal.begin_conversation();
        journal.add_conversation_line(i, i);
    }
    assert_eq!(journal.conversations.len(), JOURNAL_CONVERSATIONS);
    assert_eq!(journal.conversations[JOURNAL_CONVERSATIONS - 1], [[0u32, 0, 0]]);
}

/// `Journal::BeginConversationRecord` (0x006F4A40): the record it begins is element 0, the one `AddConversationLine`
/// (0x006F25E0) and `AddPlayerConversationLine` (0x006F26B0) add to next, not the one before it.
#[test]
fn begin_conversation_record_takes_the_lines_that_follow() {
    let mut journal = crate::world::plots::journal::Journal::default();
    journal.begin_conversation();
    journal.add_conversation_line(1, 2);
    journal.begin_conversation();
    journal.add_conversation_line(3, 4);
    journal.add_player_line(5);
    assert_eq!(journal.conversations[0], [[3u32, 4, 0], [0, 5, 1]]);
    assert_eq!(journal.conversations[1], [[1u32, 2, 0]]);
}

/// `Journal::ReadFromSave` (0x006F7290) begins a record for each saved one from the oldest (`BeginConversationRecord`
/// 0x006F4A40), so a save of more than the cap keeps the newest 25 and drops the oldest.
#[test]
fn begin_conversation_record_caps_a_saves_records_at_the_newest() {
    let saved: Vec<Vec<[u32; 3]>> = (0..=JOURNAL_CONVERSATIONS as u32).map(|i| vec![[i, i, 0]]).collect();
    let mut journal = crate::world::plots::journal::Journal::default();
    journal.read_conversations_from_save(&saved);
    assert_eq!(journal.conversations, saved[..JOURNAL_CONVERSATIONS]);
}

/// `Journal::ReadFromSave` (0x006F7290) replays a save's records through `AddConversationLine` (0x006F25E0, 0x006F80B7) from the
/// oldest, each after its record is begun, so the journal ends with the save's records, newest first, as saved.
#[test]
fn add_conversation_line_replays_a_saves_records_as_saved() {
    let saved: Vec<Vec<[u32; 3]>> = vec![vec![[3, 4, 0], [0, 5, 1]], vec![[1, 2, 0]]];
    let mut journal = crate::world::plots::journal::Journal::default();
    journal.read_conversations_from_save(&saved);
    assert_eq!(journal.conversations, saved);
}

/// `Journal::ReadFromSave` (0x006F7290) replays the conversation records from the oldest, skipping one with no lines (0x006F803D),
/// a reply by `AddPlayerConversationLine` and any other line by `AddConversationLine` (0x006F80B7).
#[test]
fn journal_read_from_save_replays_conversations_skipping_empty_ones() {
    /// Fixture: a speaker's name strref.
    const SPEAKER: u32 = 100;
    /// Fixture: a line's strref.
    const LINE: u32 = 200;
    /// Fixture: a reply's strref.
    const REPLY: u32 = 300;
    let saved = vec![
        vec![[SPEAKER, LINE, 0], [0, REPLY, 1]],
        Vec::new(),
        vec![[SPEAKER, REPLY, 0]],
    ];
    let mut journal = crate::world::plots::journal::Journal::default();
    journal.read_conversations_from_save(&saved);
    assert_eq!(
        journal.conversations,
        [vec![[SPEAKER, LINE, 0], [0, REPLY, 1]], vec![[SPEAKER, REPLY, 0]]]
    );
}

/// The journal's conversations: lines go to the newest record, none without one, the player's with speaker 0, and the
/// 26th record lets the oldest go (Journal+0x19C = 25, 0x006F4A40).
#[test]
fn the_journal_keeps_25_conversations_newest_first() {
    let mut j = Journal::default();
    j.add_conversation_line(5, 6);
    assert!(j.conversations.is_empty());
    j.begin_conversation();
    j.add_conversation_line(100, 7);
    j.add_player_line(8);
    assert_eq!(j.conversations, [vec![[100, 7, 0], [0, 8, 1]]]);
    for i in 0..30 {
        j.begin_conversation();
        j.add_conversation_line(i, i);
    }
    assert_eq!(j.conversations.len(), 25);
    assert_eq!(j.conversations[0], [[29, 29, 0]]);
    assert_eq!(j.conversations[24], [[5, 5, 0]]);
}
