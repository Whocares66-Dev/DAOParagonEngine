//! The conversation's requirements: the records the journal keeps of the conversations
//! (`Journal::BeginConversationRecord` 0x006F4A40, `AddConversationLine` 0x006F25E0, `AddPlayerConversationLine`
//! 0x006F26B0, and their replay from a save in `Journal::ReadFromSave` 0x006F7290), which the dialogue mode writes as a
//! dialogue begins and as each line and reply is said.

use crate::world::plots::journal::{JOURNAL_CONVERSATIONS, Journal};
use crate::world::worldmap::NO_STRING;

/// A journal of two records begun, the older holding (1, 2), the newer (3, 4).
fn two_records() -> Journal {
    let mut journal = Journal::default();
    journal.begin_conversation();
    journal.add_conversation_line(1, 2);
    journal.begin_conversation();
    journal.add_conversation_line(3, 4);
    journal
}

/// `Journal::AddConversationLine` (0x006F25E0) and `AddPlayerConversationLine` (0x006F26B0): with no record (the list
/// at +0x188 empty, 0x006F2614/0x006F2622, 0x006F26F2/0x006F2700) nothing is added and no record is made; otherwise the
/// line goes to the end of the first record (0x006F267C, 0x006F2697; 0x006F27B1, push_back 0x006F27CC), the newest
/// (`BeginConversationRecord` 0x006F4A40 puts it at the front), the older untouched, so a record keeps NPC lines and
/// replies in the order said.
#[test]
fn a_line_goes_to_the_end_of_the_newest_record() {
    let mut journal = Journal::default();
    journal.add_conversation_line(7, 8);
    journal.add_player_line(9);
    assert!(journal.conversations.is_empty());
    let mut journal = two_records();
    journal.add_player_line(5);
    journal.add_conversation_line(6, 12);
    let expected: Vec<Vec<[u32; 3]>> = vec![vec![[3, 4, 0], [0, 5, 1], [6, 12, 0]], vec![[1, 2, 0]]];
    assert_eq!(journal.conversations, expected);
}

/// `Journal::AddConversationLine` (0x006F25E0): the line keeps the speaker's name strref and the line's as given, its
/// Player flag 0 (`ConversationLine::ConversationLine` 0x006ECFE0, 0x006ED059). `AddPlayerConversationLine`
/// (0x006F26B0)'s is `ConversationLine(line)` (0x006ED1C0): the line strref as given, Speaker 0 (0x006ED1F8) and Player
/// 1 (0x006ED23D); the controlled creature's name it copies (0x006F271D-0x006F2760) never reaches the line (the
/// constructor at 0x006F2785 takes the line strref alone), whatever speakers the NPC lines around it name.
#[test]
fn a_line_keeps_its_strrefs_and_a_reply_is_speaker_0_with_the_player_flag() {
    let mut journal = Journal::default();
    journal.begin_conversation();
    journal.add_conversation_line(100_912, 12_194);
    journal.add_player_line(12_233);
    journal.add_conversation_line(NO_STRING, 0);
    journal.add_player_line(4);
    assert_eq!(
        journal.conversations[0],
        [[100_912u32, 12_194, 0], [0, 12_233, 1], [NO_STRING, 0, 0], [0, 4, 1]]
    );
}

/// `Journal::BeginConversationRecord` (0x006F4A40): a new empty record goes in at index 0 (InsertAt at 0x006F4AB0), the
/// records there following it unchanged and in order; it is the one the lines that follow are added to.
#[test]
fn begin_conversation_record_puts_an_empty_record_first() {
    let mut journal = two_records();
    journal.begin_conversation();
    let expected: Vec<Vec<[u32; 3]>> = vec![vec![], vec![[3, 4, 0]], vec![[1, 2, 0]]];
    assert_eq!(journal.conversations, expected);
}

/// `Journal::Journal` (0x006F6350) stores the conversations' cap 0x19 at +0x1E8 (0x006F6577). `BeginConversationRecord`
/// (0x006F4A40): past the cap (`JBE` at 0x006F4AD9) the last record, the oldest, is dropped until the cap is held, so
/// the newest 25 stay; at the cap after the insert none is dropped (the `JBE` taken).
#[test]
fn begin_conversation_record_drops_the_oldest_past_the_cap() {
    assert_eq!(JOURNAL_CONVERSATIONS, 25);
    let cap = JOURNAL_CONVERSATIONS as u32;
    for (records, oldest) in [(cap, 0), (cap + 1, 1), (cap + 5, 5)] {
        let mut journal = Journal::default();
        for i in 0..records {
            journal.begin_conversation();
            journal.add_conversation_line(i, i);
        }
        assert_eq!(journal.conversations.len(), JOURNAL_CONVERSATIONS, "{records}");
        let newest = records - 1;
        assert_eq!(journal.conversations[0], [[newest, newest, 0]], "{records}");
        assert_eq!(
            journal.conversations[JOURNAL_CONVERSATIONS - 1],
            [[oldest, oldest, 0]],
            "{records}"
        );
    }
}

/// `Journal::ReadFromSave` (0x006F7290) replays the conversation records from the oldest, each after its record is
/// begun (`BeginConversationRecord` 0x006F4A40), skipping one with no lines (0x006F803D), a reply by
/// `AddPlayerConversationLine` and any other line by `AddConversationLine` (0x006F80B7): the journal ends with the
/// save's records, newest first, as saved, and a save of more than the cap keeps the newest 25.
#[test]
fn read_from_save_replays_the_saved_records() {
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
    let mut journal = Journal::default();
    journal.read_conversations_from_save(&saved);
    assert_eq!(
        journal.conversations,
        [vec![[SPEAKER, LINE, 0], [0, REPLY, 1]], vec![[SPEAKER, REPLY, 0]]]
    );
    let saved: Vec<Vec<[u32; 3]>> = (0..=JOURNAL_CONVERSATIONS as u32).map(|i| vec![[i, i, 0]]).collect();
    let mut journal = Journal::default();
    journal.read_conversations_from_save(&saved);
    assert_eq!(journal.conversations, saved[..JOURNAL_CONVERSATIONS]);
}
